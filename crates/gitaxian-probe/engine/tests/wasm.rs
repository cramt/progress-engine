mod skip;

use gitaxian_probe_engine::{pin, wasm, Artifact, Source};

/// `core.wasm` exactly as upstream serves it, from the cache or the network.
fn core_wasm() -> Option<Vec<u8>> {
    let source = Source::default();
    let version = source.version().ok()?;
    source.get(&version, Artifact::CoreWasm, None).ok()
}

#[test]
fn the_pinned_build_is_admitted() {
    let Some(buf) = core_wasm() else {
        skip::skipped("core.wasm could not be fetched");
        return;
    };
    wasm::admit(&buf, pin::core_wasm(), false).unwrap();
}

#[test]
fn any_other_build_is_refused_unless_allowed() {
    let Some(buf) = core_wasm() else {
        skip::skipped("core.wasm could not be fetched");
        return;
    };
    let other = "0".repeat(64);
    assert!(wasm::admit(&buf, &other, false).is_err());
    wasm::admit(&buf, &other, true).unwrap();
}

#[test]
fn tag_patch_adds_exactly_two_exports() {
    let Some(buf) = core_wasm() else {
        skip::skipped("core.wasm could not be fetched");
        return;
    };
    let patched = wasm::export_internal_tags(&buf).unwrap();
    assert_eq!(patched.len(), buf.len() + 18, "patch should cost 18 bytes");
    // The import surface is untouched, so the fingerprint must survive.
    assert_eq!(
        wasm::import_fingerprint(&patched).unwrap(),
        wasm::import_fingerprint(&buf).unwrap()
    );
}
