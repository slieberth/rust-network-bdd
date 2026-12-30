use cucumber::{given, when, then, World};

use bdd_hello_world::adaptors::local_shell::{
    LocalShellAdaptor,
    ShellOutput,
};

use bdd_hello_world::analyzers::textfsm::TextFsmRecord;
use bdd_hello_world::adaptors::ssh::SshAdaptor;

mod steps;
mod reporting;

#[derive(Debug, Default, World)]
pub struct TestWorld {
    name: String,
    greeting: String,
    local_shell: Option<LocalShellAdaptor>,
    ssh: Option<SshAdaptor>,
    shell_output: Option<ShellOutput>,
    textfsm_records: Option<Vec<TextFsmRecord>>,
    json_document: Option<serde_json::Value>,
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

    let feature_path = if matches!(std::env::var("BDD_SSH_LIVE").as_deref(), Ok("1")) {
        "tests/live_features"
    } else {
        "tests/features"
    };

    let result = TestWorld::cucumber()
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