//! What production refuses to start without: the deployment's own signing key, kept
//! private, and the sample's key when a framework samples.

mod common;

use std::os::unix::fs::PermissionsExt as _;

use common::{Options, ctx_with};
use fieldlinkd::load;

async fn start_with(
    ctx: &common::Ctx,
    change: impl Fn(&mut fieldlink_service::Config),
) -> Result<(), String> {
    let mut config = ctx.state.config.clone();
    change(&mut config);
    let loaded = load::load(&config.catalog_dir, &config.data_dir).unwrap();
    fieldlinkd::with_pools(config, loaded, ctx.pool.clone(), None)
        .await
        .map(|_| ())
        .map_err(|error| error.to_string())
}

#[tokio::test]
async fn production_refuses_to_start_for_each_fault_of_its_keys() {
    let Some(ctx) = ctx_with(Options {
        development: false,
        ..Options::default()
    })
    .await
    else {
        return;
    };
    let dir =
        std::env::temp_dir().join(format!("fieldlink-start-{}", uuid::Uuid::now_v7().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    let write = |name: &str, text: &str, mode: u32| {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        path
    };
    let development = fieldlink_core::keys::hex(&fieldlink_core::keys::development_seed());
    for (path, reason) in [
        (dir.join("absent.key"), "does not exist"),
        (
            write("open.key", &"ab".repeat(32), 0o644),
            "group or others",
        ),
        (write("bad.key", "not a key", 0o600), "64 hex digits"),
        (write("dev.key", &development, 0o600), "development key"),
    ] {
        let refused = start_with(&ctx, |config| config.signing_key_file = Some(path.clone()))
            .await
            .unwrap_err();
        assert!(
            refused.contains("record.signing_key_file") && refused.contains(reason),
            "{refused}"
        );
    }
    // A framework samples and no key is configured.
    let refused = start_with(&ctx, |config| config.sample_key = None)
        .await
        .unwrap_err();
    assert!(refused.contains("acceptance.sample_key"), "{refused}");
    // With its own key the service starts.
    assert!(start_with(&ctx, |_| {}).await.is_ok());
    std::fs::remove_dir_all(dir).unwrap();
    ctx.close().await;
}

#[tokio::test]
async fn development_mode_signs_with_the_published_development_key_and_says_so() {
    let Some(ctx) = ctx_with(Options::default()).await else {
        return;
    };
    let keys = ctx
        .request("GET", "/.well-known/fieldlink-keys.json", &[], None)
        .await
        .json();
    assert_eq!(
        keys["keys"][0]["kid"],
        fieldlink_core::keys::DEVELOPMENT_KID
    );
    assert_eq!(keys["keys"][0]["development"], true);
    ctx.close().await;
}
