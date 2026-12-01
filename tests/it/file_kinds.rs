//! The kind of a changed file, by its path: what picks its icon in the file trees.

use crate::support::file_path;
use guided_review::viewer::FileKind;

fn kind(path: &str) -> FileKind {
    FileKind::of(&file_path(path))
}

#[test]
fn source_files_are_code_by_extension() {
    for path in [
        "src/Order.php",
        "app/cart.ts",
        "ui/Cart.tsx",
        "main.rs",
        "a/b.py",
        "x.go",
        "run.sh",
    ] {
        assert_eq!(kind(path), FileKind::Code, "{path}");
    }
}

#[test]
fn markdown_config_lock_and_image_files_have_their_own_kinds() {
    assert_eq!(kind("docs/README.md"), FileKind::Markdown);
    assert_eq!(kind("config.yml"), FileKind::Config);
    assert_eq!(kind("composer.json"), FileKind::Config);
    assert_eq!(kind("Cargo.toml"), FileKind::Config);
    assert_eq!(kind("Cargo.lock"), FileKind::Lock);
    assert_eq!(kind("package-lock.json"), FileKind::Lock);
    assert_eq!(kind("art/logo.PNG"), FileKind::Image);
    assert_eq!(kind("art/logo.svg"), FileKind::Image);
    assert_eq!(kind("notes.xyz"), FileKind::Other);
    assert_eq!(kind("Makefile"), FileKind::Other);
}

#[test]
fn a_lock_file_is_a_lock_though_its_extension_is_config() {
    assert_eq!(kind("composer.lock"), FileKind::Lock);
    assert_eq!(kind("yarn.lock"), FileKind::Lock);
}

#[test]
fn a_test_file_is_told_by_its_folder_or_its_name() {
    assert_eq!(kind("tests/Feature/OrderTest.php"), FileKind::Test);
    assert_eq!(kind("src/cart.test.ts"), FileKind::Test);
    assert_eq!(kind("src/cart.spec.ts"), FileKind::Test);
    assert_eq!(kind("pkg/cart_test.go"), FileKind::Test);
    assert_eq!(kind("tests/fixtures/data.json"), FileKind::Test);
    assert_eq!(kind("src/latest.rs"), FileKind::Code);
}
