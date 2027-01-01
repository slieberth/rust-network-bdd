use crate::TestWorld;
use bdd_hello_world::inventory::{Inventory, Platform};
use cucumber::{given, when, then};

#[given(expr = "an inventory file {string}")]
async fn load_inventory(world: &mut TestWorld, path: String) {
    world.inventory = Some(Inventory::from_file(path).expect("Invalid inventory"));
    world.inventory_host = None;
}

#[when(expr = "I resolve inventory host {string}")]
async fn resolve_host(world: &mut TestWorld, name: String) {
    let host = world.inventory.as_ref().expect("No inventory loaded")
        .resolve(&name).expect("Cannot resolve host");
    world.inventory_host = Some(host.clone());
}

#[then(expr = "the inventory host should use port {int}")]
async fn check_port(world: &mut TestWorld, port: u16) {
    assert_eq!(world.inventory_host.as_ref().expect("No resolved host").port, port);
}

#[then(expr = "the inventory host platform should be {string}")]
async fn check_platform(world: &mut TestWorld, platform: String) {
    let expected = match platform.as_str() {
        "linux" => Platform::Linux,
        "zebra-rs" => Platform::ZebraRs,
        "ios" => Platform::Ios,
        _ => panic!("Unknown expected platform"),
    };
    assert_eq!(world.inventory_host.as_ref().expect("No resolved host").platform, expected);
}

#[then(expr = "the inventory credential provider should be {string}")]
async fn check_credentials(world: &mut TestWorld, provider: String) {
    assert_eq!(world.inventory_host.as_ref().expect("No resolved host").credentials.provider(),
        provider.as_str());
}
