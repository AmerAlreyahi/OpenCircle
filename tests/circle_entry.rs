//! A-01: the "Circle to Search" launcher entry (Start menu, Store, desktop files): one tap
//! runs `opencircle capture`. The name is the string table's English `l_hero`.
// Windows checks text files out with CRLF: compare with LF.
fn read(p: &str) -> String {
    std::fs::read_to_string(p).unwrap().replace("\r\n", "\n")
}

fn name() -> String {
    let t = read("src/shared/app_language/strings.rs");
    let rest = &t[t.find("l_hero: \"").expect("l_hero in the string table") + 9..];
    rest[..rest.find('"').unwrap()].to_string()
}

const FILE: &str = "com.opencircle.app.circle.desktop";

#[test]
fn a01_the_desktop_file_runs_capture_under_the_features_name() {
    let d = read(&format!("packaging/{FILE}"));
    assert_eq!(d.lines().next(), Some("[Desktop Entry]"));
    for line in [
        format!("Name={}", name()),
        "Exec=opencircle capture".to_string(),
        "StartupNotify=false".to_string(),
    ] {
        assert!(d.lines().any(|l| l == line), "{line}");
    }
    assert!(!d.contains("NoDisplay"));
}

#[test]
fn a01_every_package_ships_the_entry_but_the_appimage_does_not() {
    let c = read("Cargo.toml");
    let dest = format!("usr/share/applications/{FILE}\"");
    assert_eq!(c.matches(&dest).count(), 2, "deb + rpm");
    let a = &c[c.find("[package.metadata.packager.appimage]").unwrap()..];
    let a = &a[..a.find("[package.metadata.generate-rpm]").unwrap()];
    assert!(
        !a.contains("circle.desktop\""),
        "not in the AppImage (W126)"
    );

    let w = read("assets/installer/main.wxs");
    let shortcut = format!(
        "Name=\"{}\"\n                    Description=\"Circle",
        name()
    );
    assert!(w.contains(&shortcut));
    assert!(w.contains("Arguments=\"capture\""));

    let m = read("packaging/msix/AppxManifest.xml.in");
    assert!(m.contains("uap10:Parameters=\"capture\""));
    assert!(m.contains(&format!("DisplayName=\"{}\"", name())));

    let s = read("scripts/install.sh");
    for part in [
        "$APP_ID.circle.desktop",
        "Exec=$BIN capture",
        "\"$CIRCLE\" \"$STUDIO\" \"$AUTOSTART\"; do",
    ] {
        assert!(s.contains(part), "{part}");
    }
    let d = read(&format!("packaging/{FILE}"));
    for key in ["Name=", "Comment=", "Categories=", "StartupNotify="] {
        let line = d.lines().find(|l| l.starts_with(key)).unwrap();
        assert!(s.contains(line), "{line} differs from the packaged file");
    }
}
