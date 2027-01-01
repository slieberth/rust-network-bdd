use super::*;

const LAB: &str = include_str!("../../inventory/lab.example.yml");
const BASE: &str = r#"
all:
  vars:
    host: router.example
    platform: zebra-rs
    host_fingerprint: "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
    credentials: { provider: vault, mount: secret, path: network/lab }
"#;

fn yaml_hosts(body: &str) -> String { format!("{BASE}{body}") }

#[test]
fn example_resolves_both_hosts_without_credentials_or_network() {
    let inventory = Inventory::from_yaml(LAB).unwrap();
    let zebra = inventory.resolve("zebra-rs").unwrap();
    let linux = inventory.resolve("linux").unwrap();
    assert_eq!((zebra.port, zebra.platform), (2222, Platform::ZebraRs));
    assert_eq!((linux.port, linux.platform), (22, Platform::Linux));
    assert_eq!(zebra.adaptor, Adaptor::Ssh);
    assert_eq!(zebra.connect_timeout, 10);
    assert_eq!(zebra.credentials, CredentialRef::Vault {
        mount: "secret".into(), path: "network/zebra-rs".into(),
    });
    assert_eq!(linux.credentials.provider(), "environment");
    assert_eq!(inventory.hosts().count(), 2);
    assert_eq!(zebra.groups, vec!["all".to_owned(), "routers".to_owned()]);
}

#[test]
fn file_loader_reads_example() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("inventory/lab.example.yml");
    assert_eq!(Inventory::from_file(path).unwrap().hosts().count(), 2);
}

#[test]
fn nested_precedence_host_over_child_over_parent_over_root() {
    let input = yaml_hosts(r#"  children:
    parent:
      vars: { port: 2200, connect_timeout: 20 }
      children:
        child:
          vars: { port: 2201, connect_timeout: 30 }
          hosts:
            r1: { port: 2202 }
            r2:
"#);
    let inv = Inventory::from_yaml(&input).unwrap();
    let r1 = inv.resolve("r1").unwrap();
    let r2 = inv.resolve("r2").unwrap();
    assert_eq!((r1.port, r1.connect_timeout), (2202, 30));
    assert_eq!((r2.port, r2.connect_timeout), (2201, 30));
    assert_eq!(r1.groups, ["all", "child", "parent"].map(str::to_owned).to_vec());
}

#[test]
fn root_host_gets_builtin_defaults() {
    let inv = Inventory::from_yaml(&yaml_hosts("  hosts: {r1: null}\n")).unwrap();
    let r = inv.resolve("r1").unwrap();
    assert_eq!((r.port, r.connect_timeout, r.adaptor), (22, 10, Adaptor::Ssh));
}

#[test]
fn repeated_membership_combines_equal_and_complementary_values() {
    let input = yaml_hosts(r#"  children:
    a:
      vars: {port: 2201}
      hosts: {r1: {host: r1.example}}
    b:
      vars: {port: 2201, connect_timeout: 44}
      hosts: {r1: null}
"#);
    let inv = Inventory::from_yaml(&input).unwrap();
    let r = inv.resolve("r1").unwrap();
    assert_eq!((r.port, r.connect_timeout, r.host.as_str()), (2201, 44, "r1.example"));
    assert_eq!(r.groups, ["a", "all", "b"].map(str::to_owned).to_vec());
}

#[test]
fn equal_depth_group_conflict_rejected_even_with_host_override() {
    let input = yaml_hosts(r#"  children:
    a:
      vars: {port: 2201}
      hosts: {r1: {port: 2222}}
    b:
      vars: {port: 2202}
      hosts: {r1: null}
"#);
    assert_eq!(Inventory::from_yaml(&input).unwrap_err(),
        InventoryError::Conflict { host: "r1".into(), field: "port" });
}

#[test]
fn conflicting_host_definitions_rejected() {
    let input = yaml_hosts(r#"  children:
    a:
      hosts: {r1: {port: 2201}}
    b:
      hosts: {r1: {port: 2202}}
"#);
    assert_eq!(Inventory::from_yaml(&input).unwrap_err(),
        InventoryError::Conflict { host: "r1".into(), field: "port" });
}

#[test]
fn duplicate_group_names_across_branches_rejected() {
    let input = yaml_hosts(r#"  children:
    a:
      children:
        same: {hosts: {r1: null}}
    b:
      children:
        same: {hosts: {r2: null}}
"#);
    assert_eq!(Inventory::from_yaml(&input).unwrap_err(), InventoryError::DuplicateGroup("same".into()));
}

#[test]
fn duplicate_keys_and_unknown_fields_rejected_without_raw_values() {
    for input in [
        yaml_hosts("  hosts: {r1: null, r1: null}\n"),
        yaml_hosts("  hosts: {r1: {port: 22, port: 23}}\n"),
        yaml_hosts("  children: {a: {}, a: {}}\n"),
        yaml_hosts("  hosts: {r1: {password: NEVER_LOG_ME}}\n"),
        yaml_hosts("  hosts: {r1: {credentials: {provider: vault, mount: secret, path: network/r1, password: NEVER_LOG_ME}}}\n"),
        yaml_hosts("  hosts: {r1: {platform: sonic}}\n"),
        yaml_hosts("  hosts: {r1: {port: invalid}}\n"),
        format!("{}\n---\nall: {{}}", LAB),
    ] {
        let error = Inventory::from_yaml(&input).unwrap_err();
        assert!(matches!(error, InventoryError::InvalidYaml { .. }), "{error}");
        assert!(!error.to_string().contains("NEVER_LOG_ME"));
    }
}

#[test]
fn invalid_effective_values_rejected() {
    for (field, body) in [
        ("port", "port: 0"),
        ("connect_timeout", "connect_timeout: 0"),
        ("connect_timeout", "connect_timeout: 301"),
        ("host", "host: ''"),
        ("host_fingerprint", "host_fingerprint: unverified"),
        ("credentials", "credentials: {provider: vault, mount: secret, path: ../bad}"),
        ("credentials", "credentials: {provider: environment, username_env: bad-name, key_env: SSH_KEY}"),
    ] {
        let input = yaml_hosts(&format!("  hosts: {{r1: {{{body}}}}}\n"));
        assert_eq!(Inventory::from_yaml(&input).unwrap_err(),
            InventoryError::InvalidField { host: "r1".into(), field });
    }
}

#[test]
fn missing_required_fields_are_errors() {
    for (field, input) in [
        ("host", BASE.replace("    host: router.example\n", "")),
        ("platform", BASE.replace("    platform: zebra-rs\n", "")),
        ("host_fingerprint", BASE.replace("    host_fingerprint: \"SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\"\n", "")),
        ("credentials", BASE.replace("    credentials: { provider: vault, mount: secret, path: network/lab }\n", "")),
    ] {
        let input = format!("{input}  hosts: {{r1: null}}\n");
        assert_eq!(Inventory::from_yaml(&input).unwrap_err(),
            InventoryError::InvalidField { host: "r1".into(), field });
    }
}

#[test]
fn missing_host_empty_inventory_and_invalid_name() {
    let inv = Inventory::from_yaml(LAB).unwrap();
    assert_eq!(inv.resolve("missing"), Err(InventoryError::UnknownHost));
    assert_eq!(Inventory::from_yaml("all: {}").unwrap_err(), InventoryError::EmptyInventory);
    assert_eq!(Inventory::from_yaml(&yaml_hosts("  hosts: {'bad name': null}\n")).unwrap_err(),
        InventoryError::InvalidName);
}

#[test]
fn limits_and_redaction() {
    assert_eq!(Inventory::from_yaml(&" ".repeat(1024 * 1024 + 1)).unwrap_err(), InventoryError::TooLarge);
    let inv = Inventory::from_yaml(LAB).unwrap();
    assert!(!format!("{inv:?}").contains("network/zebra-rs"));
    assert!(!format!("{:?}", inv.resolve("zebra-rs").unwrap().credentials).contains("network/zebra-rs"));
    let mut deep = String::from("all:\n");
    for i in 0..17 {
        deep.push_str(&format!("{}children:\n{}g{i}:\n", " ".repeat(2 + 4*i), " ".repeat(4 + 4*i)));
    }
    deep.push_str(&format!("{}hosts: {{r1: null}}\n", " ".repeat(70)));
    assert_eq!(Inventory::from_yaml(&deep).unwrap_err(), InventoryError::TooDeep);
}

#[test]
fn invalid_host_anywhere_prevents_partial_inventory() {
    let input = yaml_hosts("  hosts: {r1: null, r2: {port: 0}}\n");
    assert_eq!(Inventory::from_yaml(&input).unwrap_err(),
        InventoryError::InvalidField { host: "r2".into(), field: "port" });
}

#[test]
fn ios_inventory_preparation_and_password_reference_are_explicit() {
    let source = include_str!("../../inventory/ios.example.yml");
    let inv = Inventory::from_yaml(source).unwrap();
    let host = inv.resolve("R1").unwrap();
    assert_eq!(host.platform, Platform::Ios);
    assert!(host.prepare);
    assert_eq!(host.credentials.provider(), "environment-password");
    let without_prepare = Inventory::from_yaml(&source.replace("    prepare: true\n", "")).unwrap();
    assert!(!without_prepare.resolve("R1").unwrap().prepare);
    assert!(Inventory::from_yaml(&source.replace("platform: ios", "platform: linux")).is_err());
    assert!(Inventory::from_yaml(&source.replace("BDD_IOS_PASSWORD", "BAD-NAME")).is_err());
    assert!(Inventory::from_yaml(&source.replace("BDD_IOS_PASSWORD", "BDD_IOS_USERNAME")).is_err());
    assert!(Inventory::from_yaml(&source.replace("password_env: BDD_IOS_PASSWORD", "password: fixture")).is_err());
}
