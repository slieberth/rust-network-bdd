use cucumber::{given, when, then, World};

use bdd_hello_world::adaptors::local_shell::{
    LocalShellAdaptor,
    ShellOutput,
};

use bdd_hello_world::analyzers::textfsm::TextFsmRecord;
use bdd_hello_world::adaptors::ssh::{SshAdaptor, PersistentSshSession};

use bdd_hello_world::inventory::{Inventory, ResolvedHost};

use bdd_hello_world::{adaptors::rest::{RestAdaptor, RestRequest, RestResponse}, inventory::RestInventory};

mod steps;
mod reporting;

#[derive(Debug, Default, World)]
pub struct TestWorld {
    name: String,
    greeting: String,
    local_shell: Option<LocalShellAdaptor>,
    ssh: Option<SshAdaptor>,
    persistent_ssh: Option<PersistentSshSession>,
    shell_output: Option<ShellOutput>,
    textfsm_records: Option<Vec<TextFsmRecord>>,
    json_document: Option<serde_json::Value>,
    inventory: Option<Inventory>,
    inventory_host: Option<ResolvedHost>,
    rest_inventory: Option<RestInventory>,
    rest: Option<RestAdaptor>,
    rest_request: Option<RestRequest>,
    rest_response: Option<RestResponse>,
}


#[given(expr = "my name is {string}")]
async fn set_name(
    world: &mut TestWorld,
    name: String,
) {
    world.name = name;
}

#[when("I generate a greeting")]
async fn generate_greeting(world: &mut TestWorld) {
    world.greeting = format!("Hello {}!", world.name);
}

#[then(expr = "the greeting should be {string}")]
async fn check_greeting(
    world: &mut TestWorld,
    expected: String,
) {
    assert_eq!(world.greeting, expected);
}

#[tokio::main]
async fn main() {
    use cucumber::{writer, WriterExt as _};
    use std::fs;

    let report_file = "allure-results/cucumber.json";

    fs::create_dir_all("allure-results").unwrap();

    let file = fs::File::create(report_file).unwrap();

    let rest_live = matches!(std::env::var("BDD_REST_LIVE").as_deref(), Ok("1"));
    let ssh_live = matches!(std::env::var("BDD_SSH_LIVE").as_deref(), Ok("1"));
    assert!(!(rest_live && ssh_live), "Select either REST or SSH live features");
    let feature_path = if rest_live {
        "tests/rest_live_features"
    } else if ssh_live {
        if matches!(std::env::var("BDD_SSH_CLEANUP_FAILURE").as_deref(), Ok("1")) {
            "tests/cleanup_failure_features"
        } else {
            "tests/live_features"
        }
    } else {
        "tests/features"
    };

    let result = TestWorld::cucumber()
        .after(|_, _, _, _, world| Box::pin(async move {
            if let Some(world) = world {
                if let Some(session) = world.persistent_ssh.as_mut() {
                    let closed = session.close().await.expect("SSH scenario cleanup failed");
                    if closed > 0 {
                        tracing::info!("SSH scenario cleanup: closed {closed} session(s)");
                    }
                }
            }
        }))
        .init_tracing()
        .with_writer(
            writer::Basic::stdout()
                .summarized()
                .tee::<TestWorld, _>(
                    writer::Json::for_tee(file)
                )
                .normalized()
        )
        .run(feature_path)
        .await;

    let failed =
        writer::Stats::<TestWorld>::execution_has_failed(&result);

    drop(result);

    let count =
        reporting::prepare_allure_attachments(report_file)
            .expect("Cannot prepare Allure attachments");

    println!(
        "Allure CLI attachments formatted: {}",
        count
    );

    if failed {
        std::process::exit(1);
    }
}