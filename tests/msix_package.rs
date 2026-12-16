//! The Microsoft Store package (packaging/msix, docs/RELEASING.md): the manifest says what Partner
//! Center says, every logo it names exists, the version rule holds, and the package stays out of
//! the frozen update channel. (MakeAppx validates the manifest itself in CI.)
use std::path::Path;
#[cfg(unix)]
use std::process::Command;

const MANIFEST: &str = include_str!("../packaging/msix/AppxManifest.xml.in");
const WORKFLOW: &str = include_str!("../.github/workflows/release.yml");

#[test]
fn the_manifest_carries_partner_centers_identity() {
    for exact in [
        r#"Name="AmerAlreyahi.250627D672972""#,
        r#"Publisher="CN=658C22F3-C82E-4F84-82B5-7503977789C2""#,
        r#"Version="@VERSION@""#,
        "<PublisherDisplayName>Amer Alreyahi</PublisherDisplayName>",
        "<DisplayName>Open Circle</DisplayName>",
        r#"<rescap:Capability Name="runFullTrust" />"#,
        r#"Category="windows.startupTask""#,
        r#"Category="windows.appExecutionAlias""#,
        r#"Category="windows.fileTypeAssociation""#,
        r#"TaskId="OpenCircleStartup""#, // the id the app asks Windows for (shared/platform/package.rs)
    ] {
        assert!(MANIFEST.contains(exact), "manifest lacks {exact}");
    }
    let tags =
        |open: &str, close: &str| MANIFEST.matches(open).count() == MANIFEST.matches(close).count();
    assert!(tags("<Application ", "</Application>") && tags("<Extensions>", "</Extensions>"));
}

#[test]
fn every_logo_the_manifest_names_is_baked() {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("packaging/msix/Assets");
    let mut named = 0;
    for chunk in MANIFEST.split(r#"Assets\"#).skip(1) {
        let base = chunk
            .split(['"', '<'])
            .next()
            .unwrap()
            .trim_end_matches(".png");
        for scale in [100, 200] {
            assert!(
                assets.join(format!("{base}.scale-{scale}.png")).is_file(),
                "{base} scale-{scale}"
            );
        }
        named += 1;
    }
    assert!(named >= 4, "{named} logos named");
    for size in [16, 24, 32, 48, 256] {
        for alt in ["", "_altform-unplated"] {
            assert!(
                assets
                    .join(format!("Square44x44Logo.targetsize-{size}{alt}.png"))
                    .is_file()
            );
        }
    }
}

#[cfg(unix)]
fn version(v: &str) -> (bool, String) {
    let out = Command::new("bash")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/scripts/msix-version.sh"
        ))
        .arg(v)
        .output()
        .expect("bash");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).trim().into(),
    )
}

// the scripts and workflow files run on the Linux runner (bash, LF line ends)
#[cfg(unix)]
#[test]
fn the_store_version_is_x_y_z_0_and_never_starts_with_0() {
    assert_eq!(version("1.0.0"), (true, "1.0.0.0".into()));
    assert_eq!(version("2.10.3"), (true, "2.10.3.0".into()));
    for bad in ["0.6.4", "0.0.1", "1.0", "1.0.0.0", "1.x.0", "01.0.0"] {
        assert!(!version(bad).0, "{bad} must be refused");
    }
}

#[test]
fn the_package_is_its_own_artifact_not_a_release_asset() {
    assert!(WORKFLOW.contains("scripts/msix-version.sh"));
    assert!(
        WORKFLOW.contains("makeappx"),
        "MakeAppx builds and validates it"
    );
    assert!(
        WORKFLOW.contains("store-msix-test"),
        "the test-signed copy is its own artifact"
    );
    // the frozen channel: sums and the release's file list never name the package
    for line in WORKFLOW
        .lines()
        .filter(|l| l.contains("SHA256SUMS") || l.contains("files:"))
    {
        assert!(!line.to_lowercase().contains("msix"), "{line}");
    }
    assert!(!WORKFLOW.contains("dist/*.msix"));
}

#[test]
fn the_bundled_runtime_has_the_apps_own_pin() {
    let sha = "18370c375f07357fa5874344a9d9ac17e6b6fe1eb18b1dd209d79483b4470257";
    assert!(
        WORKFLOW.contains(sha),
        "the workflow checks onnxruntime.dll against the pin"
    );
    assert!(include_str!("../src/features/text_reading/models.rs").contains(sha));
}

/// The automatic Store submission is off until the owner adds the secrets: without them the script
/// ends with a notice and success, whatever the tag is, and the workflow is its own file.
// the scripts and workflow files run on the Linux runner (bash, LF line ends)
#[cfg(unix)]
#[test]
fn the_store_submission_skips_cleanly_without_secrets() {
    let run = |tag: &str| {
        let mut cmd = Command::new("bash");
        cmd.arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/scripts/store-submit.sh"
        ))
        .arg(tag);
        for v in [
            "MSSTORE_TENANT_ID",
            "MSSTORE_CLIENT_ID",
            "MSSTORE_CLIENT_SECRET",
            "MSSTORE_SELLER_ID",
        ] {
            cmd.env_remove(v);
        }
        cmd.output().expect("bash")
    };
    for tag in ["v1.0.0", "v0.6.4"] {
        let out = run(tag);
        assert!(out.status.success(), "{tag}: {out:?}");
        assert!(
            String::from_utf8_lossy(&out.stdout).contains("skipped"),
            "{tag}: {out:?}"
        );
    }
    let wf = include_str!("../.github/workflows/store-submit.yml");
    assert!(wf.contains("types: [published]") && wf.contains("!github.event.release.prerelease"));
    assert!(wf.contains("msstore") && wf.contains("MSSTORE_SELLER_ID"));
    assert!(
        !WORKFLOW.contains("msstore"),
        "the release workflow never depends on the submission"
    );
}

/// A fake `gh` and `msstore` on PATH: the script's own decisions run for real.
/// `runs` = what `gh run list` answers; `artifact` = the (msix text, sha256 file text) each run holds.
#[cfg(unix)]
fn submit(runs: &str, artifacts: &[(&str, &str)]) -> (std::process::Output, String) {
    let dir = std::env::temp_dir().join(format!(
        "oc-submit-{}-{}",
        std::process::id(),
        runs.len() + artifacts.len()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    for (i, (msix, sha)) in artifacts.iter().enumerate() {
        std::fs::write(dir.join(format!("m{i}.msix")), msix).unwrap();
        std::fs::write(dir.join(format!("m{i}.sha")), sha).unwrap();
    }
    let gh = r#"#!/bin/bash
case "$1 $2" in
  "api repos/x/y/git/ref/tags/v1.0.0") echo '{"object":{"type":"tag","sha":"t1"}}' ;;
  "api repos/x/y/git/tags/t1") echo '{"object":{"type":"commit","sha":"c0ffee"}}' ;;
  "run list") cat "$D/runs.json" ;;
  "run download")
    run=$3; dest=""; while [ $# -gt 0 ]; do [ "$1" = --dir ] && dest=$2; shift; done
    n=$(( ${run:-0} - 100 )); mkdir -p "$dest"
    cp "$D/m$n.msix" "$dest/OpenCircle-1.0.0-x64.msix"; cp "$D/m$n.sha" "$dest/OpenCircle-1.0.0-x64.msix.sha256" ;;
  *) echo "unexpected gh $*" >&2; exit 9 ;;
esac
"#;
    std::fs::write(dir.join("runs.json"), runs).unwrap();
    std::fs::write(dir.join("bin/gh"), gh).unwrap();
    std::fs::write(
        dir.join("bin/msstore"),
        "#!/bin/bash\necho \"$@\" >> \"$D/msstore.log\"\n",
    )
    .unwrap();
    for f in ["gh", "msstore"] {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            dir.join("bin").join(f),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }
    let path = format!(
        "{}:{}",
        dir.join("bin").display(),
        std::env::var("PATH").unwrap()
    );
    let out = Command::new("bash")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/scripts/store-submit.sh"
        ))
        .arg("v1.0.0")
        .current_dir(&dir)
        .env("PATH", path)
        .env("D", &dir)
        .env("GH_REPO", "x/y")
        .envs(
            [
                "MSSTORE_TENANT_ID",
                "MSSTORE_CLIENT_ID",
                "MSSTORE_CLIENT_SECRET",
                "MSSTORE_SELLER_ID",
            ]
            .map(|k| (k, "s")),
        )
        .output()
        .expect("bash");
    let log = std::fs::read_to_string(dir.join("msstore.log")).unwrap_or_default();
    (out, log)
}

#[cfg(unix)]
fn sha_of(text: &str) -> String {
    let out = Command::new("bash")
        .args([
            "-c",
            &format!("printf %s '{text}' | sha256sum | cut -d' ' -f1"),
        ])
        .output()
        .unwrap();
    format!(
        "{}  OpenCircle-1.0.0-x64.msix\n",
        String::from_utf8_lossy(&out.stdout).trim()
    )
}

#[cfg(unix)]
fn run(id: u32, event: &str, sha: &str) -> String {
    format!(r#"{{"databaseId":{id},"headSha":"{sha}","event":"{event}"}}"#)
}

#[cfg(unix)]
#[test]
fn the_store_submission_takes_only_the_tags_own_push_run_and_a_matching_package() {
    let good = sha_of("pkg");
    // the tag's push run, with a matching package: submitted
    let (out, log) = submit(
        &format!("[{}]", run(100, "push", "c0ffee")),
        &[("pkg", &good)],
    );
    assert!(out.status.success(), "{out:?}");
    assert!(
        log.contains("publish") && log.contains("9P2SD5QMXQ35"),
        "{log}"
    );
    // a manual run, or a run on another commit, is not the tag's: refused, nothing sent
    for runs in [
        run(100, "workflow_dispatch", "c0ffee"),
        run(100, "push", "other"),
    ] {
        let (out, log) = submit(&format!("[{runs}]"), &[("pkg", &good)]);
        assert!(!out.status.success() && log.is_empty(), "{runs}: {out:?}");
        assert!(String::from_utf8_lossy(&out.stdout).contains("refused"));
    }
    // a package that does not match its sha256 file: refused
    let (out, log) = submit(
        &format!("[{}]", run(100, "push", "c0ffee")),
        &[("pkg", &sha_of("other"))],
    );
    assert!(!out.status.success() && log.is_empty(), "{out:?}");
    // two runs on the commit with different packages: refused; with the same package: fine
    let both = format!(
        "[{},{}]",
        run(100, "push", "c0ffee"),
        run(101, "push", "c0ffee")
    );
    let (out, log) = submit(&both, &[("pkg", &good), ("pkg2", &sha_of("pkg2"))]);
    assert!(!out.status.success() && log.is_empty(), "{out:?}");
    let (out, log) = submit(&both, &[("pkg", &good), ("pkg", &good)]);
    assert!(out.status.success() && log.contains("publish"), "{out:?}");
}

// the scripts and workflow files run on the Linux runner (bash, LF line ends)
#[cfg(unix)]
#[test]
fn the_package_has_its_sha256_file_in_the_same_artifact() {
    assert!(
        WORKFLOW.contains(".sha256"),
        "the package's own hash is written beside it"
    );
    assert!(
        WORKFLOW.contains("path: msix/*\n"),
        "the hash file travels in store-msix"
    );
}
