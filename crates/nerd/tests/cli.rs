use std::process::Command;

#[test]
fn prints_the_placeholder_and_exits_0() {
    let out = Command::new(env!("CARGO_BIN_EXE_nerd")).output().unwrap();
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim_end(),
        "nerd. (under construction)"
    );
}
