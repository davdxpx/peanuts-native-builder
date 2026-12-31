// Developed by @davdxpx
//! test_builder_gui.py and the words of test_add_update.py: the command, the lines, the problems, reading a game.

use super::*;
use crate::build::*;
use crate::game::*;

const ONE: &str = "0100000000010000";
const UPDATE: &str = "0100000000010800";

fn packer(repo: &Path) -> Packer {
    Packer {
        python: python(),
        repo: repo.into(),
    }
}

fn has(cmd: &[String], flag: &str) -> bool {
    cmd.iter().any(|c| c == flag)
}

#[test]
fn build_command_flags() {
    let t = Temp::new();
    let imp = put(&t.0.join("nximport_cli.exe"), b"MZ");
    let args = BuildArgs {
        inputs: vec!["game.nsp".into(), "update.nsp".into()],
        keys: "prod.keys".into(),
        output: "out_dir".into(),
        importer: Some(imp),
        update: "131072".into(),
        jobs: "4".into(),
        no_shaders: true,
        any_version: true,
        force_nup: true,
        dry_run: true,
        push: true,
        serial: "ABC123".into(),
        ..BuildArgs::default()
    };
    let p = Packer {
        python: "python.exe".into(),
        repo: t.0.clone(),
    };
    let cmd = build_command(&p, &args).unwrap();
    assert_eq!(cmd[0], "python.exe");
    for flag in [
        "--keys",
        "--update",
        "--nup",
        "--importer",
        "--any-version",
        "--force-nup",
        "--dry-run",
        "--push",
        "--serial",
        "--",
        "-J",
        "--no-shaders",
    ] {
        assert!(has(&cmd, flag), "{flag}");
    }
    assert!(build_command(&p, &BuildArgs::default()).is_err());
}

#[test]
fn build_command_direct_nup_uses_out_flag() {
    let t = Temp::new();
    let nup = put(
        &t.0.join("Persona 4 Golden [010062B01525C000][v131072].nup"),
        b"NUP",
    );
    let args = BuildArgs {
        inputs: vec![s(&nup)],
        output: s(&t.0.join("out_dir")),
        jobs: "6".into(),
        ..BuildArgs::default()
    };
    let cmd = build_command(
        &Packer {
            python: "python.exe".into(),
            repo: t.0.clone(),
        },
        &args,
    )
    .unwrap();
    assert!(!has(&cmd, "--nup") && has(&cmd, "--") && has(&cmd, "-J"));
    let at = cmd.iter().position(|c| c == "--out").unwrap();
    assert_eq!(
        PathBuf::from(&cmd[at + 1]),
        t.0.join("out_dir")
            .join("010062B01525C000-work")
            .join("android-pack")
    );
}

#[test]
fn parse_progress_lines() {
    assert_eq!(
        parse_progress_line("progress: 12/40"),
        Some(Hint::Progress {
            step: "find",
            done: 12,
            total: 40
        })
    );
    assert_eq!(
        parse_progress_line("progress 500 1000 code"),
        Some(Hint::Progress {
            step: "code",
            done: 500,
            total: 1000
        })
    );
    assert_eq!(
        parse_progress_line("progress 2310 5480 check"),
        Some(Hint::Progress {
            step: "make",
            done: 2310,
            total: 5480
        })
    );
    assert_eq!(
        parse_progress_line("  [  31.2s] 0123456789abcdef.nca            4096 / 11220 MiB"),
        Some(Hint::Progress {
            step: "import",
            done: 4096,
            total: 11220
        })
    );
    assert_eq!(
        parse_progress_line("[RED] no keys file at x"),
        Some(Hint::Problem("no keys file at x".into()))
    );
    assert_eq!(parse_progress_line("probing the inputs"), None);
    assert_eq!(
        parse_progress_line("pack: C:\\games\\0100-work\\android-pack"),
        Some(Hint::PackOut("C:\\games\\0100-work\\android-pack".into()))
    );
    assert_eq!(
        parse_progress_line("game:   C:\\g.nup (dry run: nothing written)"),
        Some(Hint::GameOut("C:\\g.nup".into()))
    );
    assert_eq!(
        parse_progress_line("+ python push-pack.py x"),
        Some(Hint::Step("copy"))
    );
}

#[test]
fn overall_progress_only_goes_up() {
    let steps = build_steps(true, false, true);
    assert_eq!(steps, STEPS.iter().map(|s| s.0).collect::<Vec<_>>());
    let seen: Vec<f64> = steps
        .iter()
        .flat_map(|s| [0.0, 0.5, 1.0].map(|f| overall_fraction(&steps, s, f)))
        .collect();
    assert!(seen.windows(2).all(|w| w[0] <= w[1]));
    assert_eq!((seen[0], *seen.last().unwrap()), (0.0, 1.0));
    assert_eq!(build_steps(false, true, false), ["code", "finish"]);
    assert_eq!(overall_fraction(&["code"], "import", 1.0), 0.0);
}

#[test]
fn problems_in_words() {
    let (title, advice) = explain_problem(&[
        "profile 01 has no build for update v9 (the profile supports: v1 (1.0), v2 (1.1)); pass --any-version to pack it anyway".into(),
    ]);
    assert_eq!(title, "This update is not supported yet");
    assert!(advice.contains("Supported: v1 (1.0), v2 (1.1)."));
    assert_eq!(
        explain_problem(&["no keys file at x".into()]).0,
        "prod.keys is missing"
    );
    assert_eq!(explain_problem(&[]).0, "The build did not finish");
    let missing = "FileNotFoundError: [Errno 2] No such file or directory: 'C:\\B\\upstream\\dm\\gfx\\../ios/tools/ios_metal.py'";
    assert_eq!(
        explain_problem(&[
            missing.into(),
            "[RED] pack_android.py failed (exit code 1)".into()
        ])
        .0,
        "A part of the builder is missing"
    );
}

const PROBE: &str = "C:\\g\\Game [0100000000010000][v0].nsp  (1 title, 0.02s)
  title 0100000000010000  app 0100000000010000  kind base  version 0  name \"Sample: Game\"  publisher \"Maker\"
  size 0100000000010000  1000  unpack 0  check 0
C:\\g\\Game (2 titles).nsp  (2 titles, 0.01s)
  title 0100000000010800  app 0100000000010000  kind update  version 393216  name \"Sample: Game\"  publisher \"Maker\"
  title 0100000000011001  app 0100000000010000  kind dlc  version 0  name \"\"  publisher \"\"
  size 0100000000010800  200  unpack 30  check 0
  size 0100000000011001  4  unpack 0  check 0
";

#[test]
fn a_game_from_its_files() {
    let titles = parse_probe(PROBE);
    assert_eq!(
        titles.iter().map(|t| t.kind.as_str()).collect::<Vec<_>>(),
        ["base", "update", "dlc"]
    );
    assert_eq!(titles[2].file, "C:\\g\\Game (2 titles).nsp");
    let t = Temp::new();
    let p = packer(&t.0);
    assert_eq!(p.describe_game(&titles).support.support, "profile");
    put(
        &t.0.join("dm/games").join(ONE).join("game.tsv"),
        b"name\tSAMPLE\nbuild\tv393216\t1.4.1\tmain=00\nbuild\tv65536\t?\tmain=01\n",
    );
    let got = p.describe_game(&titles);
    assert_eq!(
        (
            got.name.as_str(),
            got.version.as_str(),
            got.dlc,
            got.support.support.as_str()
        ),
        ("Sample: Game", "1.4.1", 1, "ready")
    );
    assert_eq!((got.size, got.unpack), (1204, 30));
    assert_eq!(p.support(ONE, Some(1)).support, "version");
    assert_eq!(
        p.list_games(),
        [ProfileGame {
            app: ONE.into(),
            name: "SAMPLE".into(),
            versions: "1.4.1, v65536".into()
        }]
    );
    put(
        &p.script(),
        b"import sys\nPC_DECODE = {}\ndef check_device_steps(app): sys.exit('not here')\n",
    );
    assert_eq!(p.support(ONE, Some(393216)).support, "phone");
    assert_eq!(p.phone_only_reason(ONE), "not here");
    let nowhere = packer(Path::new("."));
    assert_eq!(nowhere.describe_game(&titles[1..]).problem, "base");
    let other = Title {
        app: "0100000000020000".into(),
        ..titles[0].clone()
    };
    let mut both = titles.clone();
    both.push(other);
    assert_eq!(nowhere.describe_game(&both).problem, "several");
}

#[test]
fn a_stopped_import_leaves_nothing() {
    let t = Temp::new();
    let nup = t.0.join("Game [0100000000010000][v0].nup");
    put(&t.0.join(format!("{}.tmp", path_name(&nup))), b"half");
    put(
        &t.0.join(format!(".{}.tmp.unpack", path_name(&nup)))
            .join("base.nca"),
        b"x",
    );
    put(&t.0.join("Game.nsp"), b"game");
    drop_unfinished_import(&nup);
    let left: Vec<String> = std::fs::read_dir(&t.0)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(left, ["Game.nsp"]);
}

#[test]
fn an_own_oodle_worker_builds_on_the_pc() {
    assert!(oodle_blocks(true, true, ""));
    assert!(!oodle_blocks(true, true, "C:/ooz.exe"));
    assert!(!oodle_blocks(true, false, ""));
    assert!(!oodle_blocks(false, true, ""));
    let t = Temp::new();
    let p = packer(&t.0);
    put(
        &p.script(),
        b"PC_DECODE = {'0100A00000000000': 1}\ndef check_device_steps(app): pass\n",
    );
    let here = std::env::var("DM_OODLE_OOZ").unwrap_or_default().is_empty() && cfg!(windows);
    assert_eq!(!p.phone_only_reason("0100A00000000000").is_empty(), here);
    assert_eq!(p.phone_only_reason("0100B00000000000"), "");
}

#[test]
fn tool_check() {
    let rows = parse_tool_check(
        "ok Python 3.14: 3.14.10 (C:\\x)\n[RED] spirv-val: not found\nok lz4\n[RED] Tk (the window): missing\n",
    );
    let got: Vec<(&str, bool)> = rows.iter().map(|r| (r.name.as_str(), r.ok)).collect();
    assert_eq!(
        got,
        [("Python 3.14", true), ("spirv-val", false), ("lz4", true)]
    );
}

#[test]
fn tool_env_isolates_dotnet_and_unbuffers() {
    let t = Temp::new();
    let dotnet = t.0.join("env").join("dotnet");
    std::fs::create_dir_all(&dotnet).unwrap();
    let py = put(&t.0.join("env").join("python.exe"), b"");
    let repo = t.0.join("upstream");
    put(&repo.join(".builder_upstream.json"), b"\xef\xbb\xbf{\"repo\": \"igawa6/peanuts-native\", \"branch\": \"dev\", \"sha\": \"abc12345\"}");
    let env = tool_env(
        &Packer {
            python: py,
            repo: repo.clone(),
        },
        None,
        [("PATH".to_string(), "C:\\Windows".to_string())],
    );
    assert_eq!(env["PYTHONUNBUFFERED"], "1");
    assert_eq!(env["DOTNET_ROOT"], s(&dotnet));
    assert_eq!(env["DOTNET_MULTILEVEL_LOOKUP"], "0");
    let sep = if cfg!(windows) { ';' } else { ':' };
    assert!(env["PATH"].split(sep).any(|p| p == s(&dotnet)));
    assert_eq!(env["DM_PACKER_COMMIT"], "abc12345");
    assert_eq!(env["PEANUTS_REPO"], s(&repo));
}

#[test]
fn tool_env_ignores_latest_placeholder_sha() {
    let t = Temp::new();
    put(
        &t.0.join(".builder_upstream.json"),
        b"{\"sha\": \"latest\"}",
    );
    let env = tool_env(
        &Packer {
            python: "python".into(),
            repo: t.0.clone(),
        },
        None,
        [("PATH".to_string(), String::new())],
    );
    assert!(!env.contains_key("DM_PACKER_COMMIT"));
}

#[test]
fn export_for_phone_nup() {
    let t = Temp::new();
    let nup = put(
        &t.0.join("Persona 4 Golden [010062B01525C000][v131072].nup"),
        b"NUP",
    );
    let icon = put(&nup.with_extension("png"), b"PNG");
    let pack = t.0.join("010062B01525C000-work").join("android-pack");
    put(&pack.join("manifest.json"), b"{}");
    let out = export_for_phone(&s(&nup), &pack, &t.0.join("phone_export")).unwrap();
    assert_eq!(path_name(&out), "Persona 4 Golden");
    assert!(out.join(path_name(&nup)).is_file() && out.join(path_name(&icon)).is_file());
    assert!(
        out.join("010062B01525C000-work/android-pack/manifest.json")
            .is_file()
    );
}

#[test]
fn export_for_phone_flat_dump() {
    let t = Temp::new();
    let dump = t.0.join("MyGame");
    put(&dump.join("exefs").join("main"), b"NSO0");
    let pack = t.0.join("0100000000010000-work").join("android-pack");
    put(&pack.join("pack.tsv"), b"title_id\t0100000000010000\n");
    let out = export_for_phone(&s(&dump), &pack, &t.0.join("phone_export")).unwrap();
    assert!(out.join("exefs").join("main").is_file());
    assert!(
        out.join("0100000000010000-work/android-pack/pack.tsv")
            .is_file()
    );
    assert!(export_for_phone("", &t.0.join("none"), &t.0).is_err());
}

#[test]
fn the_update_title_id() {
    assert_eq!(update_title(ONE), UPDATE);
    assert_eq!(update_title("short"), "");
}

#[test]
fn the_wanted_update() {
    let builds: Builds = [(131072, "1.2.0".to_string()), (65536, "1.1.0".to_string())]
        .into_iter()
        .collect();
    let (wanted, needs) = wanted_update(&builds, ONE, 0);
    assert_eq!(
        wanted,
        Wanted {
            version: Some(131072),
            label: "1.2.0".into(),
            title: UPDATE.into()
        }
    );
    assert_eq!(needs, "Needs update 1.2.0 (v131072).");
    let one: Builds = [(131072, "1.2.0".to_string())].into_iter().collect();
    assert_eq!(
        wanted_update(&one, ONE, 196608).1,
        "Needs update 1.2.0 (v131072). The files have a newer one, v196608."
    );
    let base: Builds = [(0, "1.0.0".to_string())].into_iter().collect();
    assert_eq!(
        wanted_update(&base, ONE, 65536),
        (
            Wanted::default(),
            "Only the base game 1.0.0 is supported. Remove the update from the game's files."
                .into()
        )
    );
    assert_eq!(serde_json::to_string(&Wanted::default()).unwrap(), "{}");
}

#[test]
fn what_is_in_a_game() {
    let t = |f: &str, kind: &str, id: String, v: u64| title(f, ONE, &id, kind, v, "");
    let titles = [
        t("d.nsp", "dlc", format!("{}1001", &ONE[..12]), 0),
        t("d.nsp", "dlc", format!("{}1002", &ONE[..12]), 0),
        t("u.nsp", "update", UPDATE.into(), 131072),
        t("b.nsp", "base", ONE.into(), 0),
    ];
    let (parts, line) = game_parts(
        &titles,
        ONE,
        &[(131072, "1.2.0".to_string())].into_iter().collect(),
    );
    assert_eq!(line, "Base v0 · Update 1.2.0 · 2 DLC");
    let got: Vec<(&str, &str, bool)> = parts
        .iter()
        .map(|p| (p.name.as_str(), p.words.as_str(), p.base))
        .collect();
    assert_eq!(
        got,
        [
            ("b.nsp", "Base v0", true),
            ("u.nsp", "Update 1.2.0", false),
            ("d.nsp", "2 DLC", false)
        ]
    );
}

#[test]
fn inputs_are_sorted_by_kind_and_a_folder_is_looked_through_one_level() {
    let t = Temp::new();
    let folder = t.0.join("games");
    std::fs::create_dir_all(folder.join("Dumped [0100000000020000]").join("exefs")).unwrap();
    put(
        &folder
            .join("deeper")
            .join("Hidden [0100000000010000][v393216].nup"),
        b"NUP",
    );
    let packed = put(
        &folder.join("Packed [0100000000010000][v393216].nup"),
        b"NUP",
    );
    let nsp = put(&folder.join("Game.NSP"), b"NSP");
    put(&folder.join(".hidden.nsp"), b"NSP");
    let (nups, dumps, files) = sort_inputs(&[s(&folder), s(&packed)]);
    assert_eq!(nups, [s(&packed)]);
    assert_eq!(dumps, [s(&folder.join("Dumped [0100000000020000]"))]);
    assert_eq!(files, [s(&nsp)]);
    assert_eq!(collect_import_files(&[s(&folder)]), [s(&nsp)]);
    assert_eq!(
        tag_number("Packed [0100000000010000][v393216]"),
        Some(393216)
    );
    assert_eq!(title_id("Odd [NOTAHEXTITLEID!!][v1]"), "");
}

#[test]
fn a_count_replaces_its_last_line() {
    let mut log = Log::default();
    for line in ["progress: 1/9", "progress: 2/9"] {
        log.add(line, "find");
    }
    log.add("done", "");
    assert_eq!(log.lines, ["progress: 2/9", "done"]);
    assert_eq!(
        (
            Log::tone("[RED] x"),
            Log::tone("[YELLOW] x"),
            Log::tone("$ x"),
            Log::tone("x")
        ),
        ("bad", "warn", "quiet", "")
    );
}

#[test]
fn the_command_line_is_quoted_as_windows_reads_it() {
    let cmd: Vec<String> = ["python", "C:\\a b\\x.py", "say \"hi\"", ""]
        .map(String::from)
        .to_vec();
    assert_eq!(
        command_line(&cmd),
        r#"python "C:\a b\x.py" "say \"hi\"" """#
    );
    assert_eq!(thousands(1234567), "1,234,567");
}

#[test]
fn native_kit_discovery_windows_and_linux_layouts() {
    let win = Temp::new();
    let p_win = Packer {
        python: "python.exe".into(),
        repo: win.0.clone(),
    };
    assert_eq!(p_win.native_binary(), None);
    assert_eq!(p_win.xlate_lib(), None);
    assert_eq!(p_win.spirv_val_lib(), None);
    assert_eq!(p_win.unoodle_binary(), None);

    let bin_exe = put(&win.0.join("bin/peanuts-pack.exe"), b"MZ");
    let xlate_dll = put(&win.0.join("lib/libdmsh_xlate.dll"), b"MZ");
    let val_dll = put(&win.0.join("bin/SPIRV-Tools-shared.dll"), b"MZ");
    let unoodle_exe = put(&win.0.join("tools/unoodle.exe"), b"MZ");

    let lin = Temp::new();
    let p_lin = Packer {
        python: "python3".into(),
        repo: lin.0.clone(),
    };
    let bin_lin = put(&lin.0.join("peanuts-pack"), b"\x7fELF");
    let xlate_so = put(&lin.0.join("lib/libdmsh_xlate.so"), b"\x7fELF");
    let val_so = put(&lin.0.join("lib/libSPIRV-Tools-shared.so"), b"\x7fELF");
    let unoodle_lin = put(&lin.0.join("bin/unoodle"), b"\x7fELF");

    if cfg!(windows) {
        assert_eq!(p_win.native_binary(), Some(bin_exe));
        assert_eq!(p_win.xlate_lib(), Some(xlate_dll));
        assert_eq!(p_win.spirv_val_lib(), Some(val_dll));
        assert_eq!(p_win.unoodle_binary(), Some(unoodle_exe.clone()));

        let env = tool_env(&p_win, None, []);
        assert_eq!(
            env.get("DM_UNOODLE").map(String::as_str),
            Some(unoodle_exe.to_string_lossy().as_ref())
        );
        let env_override = tool_env(
            &p_win,
            None,
            [("DM_UNOODLE".into(), "/custom/unoodle".into())],
        );
        assert_eq!(
            env_override.get("DM_UNOODLE").map(String::as_str),
            Some("/custom/unoodle")
        );

        // Foreign-OS-only kit artifacts are ignored on Windows.
        assert_eq!(p_lin.native_binary(), None);
        assert_eq!(p_lin.xlate_lib(), None);
        assert_eq!(p_lin.spirv_val_lib(), None);
        assert_eq!(p_lin.unoodle_binary(), None);
    } else {
        assert_eq!(p_lin.native_binary(), Some(bin_lin));
        assert_eq!(p_lin.xlate_lib(), Some(xlate_so));
        assert_eq!(p_lin.spirv_val_lib(), Some(val_so));
        assert_eq!(p_lin.unoodle_binary(), Some(unoodle_lin));

        // Foreign-OS-only kit artifacts are ignored on non-Windows.
        assert_eq!(p_win.native_binary(), None);
        assert_eq!(p_win.xlate_lib(), None);
        assert_eq!(p_win.spirv_val_lib(), None);
        assert_eq!(p_win.unoodle_binary(), None);
    }
}

#[test]
fn xlate_lib_finds_windows_nativeaot_name_without_lib_prefix() {
    let t = Temp::new();
    let p = Packer {
        python: "python".into(),
        repo: t.0.clone(),
    };
    let bare_dll = put(&t.0.join("bin/dmsh_xlate.dll"), b"MZ");
    if cfg!(windows) {
        assert_eq!(p.xlate_lib(), Some(bare_dll));
    } else {
        assert_eq!(p.xlate_lib(), None);
    }
}

#[test]
fn unoodle_binary_clears_oodle_phone_only_reason() {
    let t = Temp::new();
    let p = packer(&t.0);
    put(
        &p.script(),
        b"PC_DECODE = {'0100A00000000000': 1}\ndef check_device_steps(app): pass\n",
    );
    let unoodle_name = if cfg!(windows) {
        "bin/unoodle.exe"
    } else {
        "bin/unoodle"
    };
    put(&t.0.join(unoodle_name), b"MZ");
    assert_eq!(p.phone_only_reason("0100A00000000000"), "");
    assert_eq!(
        p.oodle_worker_from("", "C:/dm/unoodle.exe"),
        "C:/dm/unoodle.exe"
    );
    assert_eq!(
        p.oodle_worker_from("C:/ooz.exe", "C:/dm/unoodle.exe"),
        "C:/ooz.exe"
    );
    assert!(!oodle_blocks(
        true,
        true,
        &p.oodle_worker_from("", "C:/dm/unoodle.exe")
    ));
}

#[test]
fn parse_can_build_json_all_modes_and_errors() {
    for (raw_mode, expected) in [
        ("native", CanBuildMode::Native),
        ("hybrid_python_split", CanBuildMode::HybridPythonSplit),
        ("device_only_glslc", CanBuildMode::DeviceOnlyGlslc),
        ("unsupported", CanBuildMode::Unsupported),
    ] {
        let json = format!(
            r#"{{
                "mode": "{raw_mode}",
                "input_kind": "nup",
                "reasons": ["r1"],
                "missing_formats": ["arc"],
                "needs_oodle": true,
                "needs_runtime_capture": false,
                "native_import_available": true
            }}"#
        );
        let rep = parse_can_build_json(&json).unwrap();
        assert_eq!(rep.mode, expected);
        assert_eq!(rep.input_kind, "nup");
        assert_eq!(rep.reasons, ["r1"]);
        assert_eq!(rep.missing_formats, ["arc"]);
        assert!(rep.needs_oodle);
        assert!(!rep.needs_runtime_capture);
        assert!(rep.native_import_available);
    }

    // Optional fields default cleanly when only mode is present.
    let minimal = parse_can_build_json(r#"{"mode":"native"}"#).unwrap();
    assert_eq!(minimal.mode, CanBuildMode::Native);
    assert!(minimal.input_kind.is_empty());
    assert!(minimal.reasons.is_empty());
    assert!(!minimal.needs_oodle);

    // Invalid / missing required mode fail cleanly.
    assert!(parse_can_build_json("").is_err());
    assert!(parse_can_build_json("not json").is_err());
    assert!(parse_can_build_json(r#"{"input_kind":"nup"}"#).is_err());
    assert!(parse_can_build_json(r#"{"mode":"unknown_mode"}"#).is_err());
}

#[test]
fn should_use_native_fallback_rules() {
    let t = Temp::new();
    let empty_packer = Packer {
        python: "python.exe".into(),
        repo: t.0.clone(),
    };
    let native_rep = CanBuildReport {
        mode: CanBuildMode::Native,
        ..CanBuildReport::default()
    };
    let single = BuildArgs {
        inputs: vec!["game.nup".into()],
        ..BuildArgs::default()
    };
    // Missing native binary
    assert!(!should_use_native(
        &empty_packer,
        &single,
        Some(&native_rep)
    ));

    // Install binary
    let bin_rel = if cfg!(windows) {
        "bin/peanuts-pack.exe"
    } else {
        "bin/peanuts-pack"
    };
    put(&t.0.join(bin_rel), b"MZ");
    assert!(should_use_native(&empty_packer, &single, Some(&native_rep)));

    // Missing can-build report
    assert!(!should_use_native(&empty_packer, &single, None));

    // Non-native modes fall back to Python
    for mode in [
        CanBuildMode::HybridPythonSplit,
        CanBuildMode::DeviceOnlyGlslc,
        CanBuildMode::Unsupported,
    ] {
        let rep = CanBuildReport {
            mode,
            ..CanBuildReport::default()
        };
        assert!(!should_use_native(&empty_packer, &single, Some(&rep)));
    }

    // --push falls back to Python
    let push_args = BuildArgs {
        inputs: vec!["game.nup".into()],
        push: true,
        ..BuildArgs::default()
    };
    assert!(!should_use_native(
        &empty_packer,
        &push_args,
        Some(&native_rep)
    ));

    // Multi-input falls back to Python
    let multi_args = BuildArgs {
        inputs: vec!["base.nsp".into(), "update.nsp".into()],
        ..BuildArgs::default()
    };
    assert!(!should_use_native(
        &empty_packer,
        &multi_args,
        Some(&native_rep)
    ));

    // Empty inputs falls back
    assert!(!should_use_native(
        &empty_packer,
        &BuildArgs::default(),
        Some(&native_rep)
    ));

    // query_can_build returns None cleanly on missing/non-runnable binary
    let bad = Temp::new();
    let bad_packer = Packer {
        python: "python.exe".into(),
        repo: bad.0.clone(),
    };
    assert_eq!(
        query_can_build(&bad_packer, Path::new("x.nup"), None, &[]),
        None
    );
    put(&bad.0.join(bin_rel), b"not-an-exe");
    assert_eq!(
        query_can_build(&bad_packer, Path::new("x.nup"), None, &[]),
        None
    );
}

#[test]
fn native_build_command_argv_generation() {
    let t = Temp::new();
    let p = Packer {
        python: "python.exe".into(),
        repo: t.0.clone(),
    };
    let nup = t.0.join("Sample [0100000000010000][v0].nup");
    let prof = t.0.join("dm/games/0100000000010000");
    let args = BuildArgs {
        inputs: vec![s(&nup)],
        keys: "prod.keys".into(),
        output: s(&t.0.join("out")),
        update: "131072".into(),
        jobs: "8".into(),
        any_version: true,
        force_nup: true,
        dry_run: true,
        made_by: "Peanuts Native Builder 1.5.0".into(),
        ..BuildArgs::default()
    };
    assert!(native_build_command(&p, &args, Some(&prof)).is_err());

    let bin_rel = if cfg!(windows) {
        "bin/peanuts-pack.exe"
    } else {
        "bin/peanuts-pack"
    };
    let xlate_rel = if cfg!(windows) {
        "lib/libdmsh_xlate.dll"
    } else {
        "lib/libdmsh_xlate.so"
    };
    let val_rel = if cfg!(windows) {
        "lib/libSPIRV-Tools-shared.dll"
    } else {
        "lib/libSPIRV-Tools-shared.so"
    };
    let bin = put(&t.0.join(bin_rel), b"MZ");
    let xlate = put(&t.0.join(xlate_rel), b"MZ");
    let val = put(&t.0.join(val_rel), b"MZ");
    let cmd = native_build_command(&p, &args, Some(&prof)).unwrap();
    let expected_out =
        t.0.join("out")
            .join("0100000000010000-work")
            .join("android-pack");
    assert_eq!(
        cmd,
        vec![
            s(&bin),
            "build".into(),
            s(&nup),
            "--out".into(),
            s(&expected_out),
            "--keys".into(),
            "prod.keys".into(),
            "--update".into(),
            "131072".into(),
            "-J".into(),
            "8".into(),
            "--any-version".into(),
            "--force-nup".into(),
            "--dry-run".into(),
            "--made-by".into(),
            "Peanuts Native Builder 1.5.0".into(),
            "--profile-dir".into(),
            s(&prof),
            "--repo-root".into(),
            s(&t.0),
            "--xlate-lib".into(),
            s(&xlate),
            "--spirv-val-lib".into(),
            s(&val),
            "--events".into(),
            "jsonl".into(),
        ]
    );

    // --no-shaders omits --xlate-lib and --spirv-val-lib
    let no_sh = BuildArgs {
        no_shaders: true,
        ..args.clone()
    };
    let cmd_no_sh = native_build_command(&p, &no_sh, None).unwrap();
    assert!(has(&cmd_no_sh, "--no-shaders"));
    assert!(!has(&cmd_no_sh, "--xlate-lib"));
    assert!(!has(&cmd_no_sh, "--spirv-val-lib"));
    assert!(!has(&cmd_no_sh, "--profile-dir"));

    // Rejects --push and multi-input
    assert!(
        native_build_command(
            &p,
            &BuildArgs {
                push: true,
                ..args.clone()
            },
            None
        )
        .is_err()
    );
    assert!(
        native_build_command(
            &p,
            &BuildArgs {
                inputs: vec!["a.nsp".into(), "b.nsp".into()],
                ..args
            },
            None
        )
        .is_err()
    );
}

#[test]
fn parse_jsonl_event_lines() {
    assert_eq!(
        parse_jsonl_event_line(
            r#"{"phase":"shader_build","step":"translate","done":12,"total":40,"elapsed_ms":50,"rss_mib":128}"#
        ),
        Some(Hint::Progress {
            step: "make",
            done: 12,
            total: 40
        })
    );
    assert_eq!(
        parse_jsonl_event_line(
            r#"{"phase":"shader_split","step":"scan","done":0,"total":0,"elapsed_ms":10,"rss_mib":0}"#
        ),
        Some(Hint::Step("find"))
    );
    assert_eq!(
        parse_jsonl_event_line(
            r#"{"phase":"rewrite","step":"modules","done":1,"total":3,"elapsed_ms":20,"rss_mib":0}"#
        ),
        Some(Hint::Progress {
            step: "code",
            done: 1,
            total: 3
        })
    );
    assert_eq!(
        parse_jsonl_event_line(
            r#"{"phase":"import","step":"nca","done":100,"total":400,"elapsed_ms":20,"rss_mib":0}"#
        ),
        Some(Hint::Progress {
            step: "import",
            done: 100,
            total: 400
        })
    );
    assert_eq!(
        parse_jsonl_event_line(
            r#"{"phase":"step","step":"code","done":0,"total":0,"elapsed_ms":5,"rss_mib":0}"#
        ),
        Some(Hint::Step("code"))
    );
    assert_eq!(
        parse_jsonl_event_line(
            r#"{"phase":"progress","step":"find","done":4,"total":10,"elapsed_ms":5,"rss_mib":0}"#
        ),
        Some(Hint::Progress {
            step: "find",
            done: 4,
            total: 10
        })
    );
    assert_eq!(
        parse_jsonl_event_line(
            r#"{"phase":"shader_build","step":"warning","done":0,"total":0,"elapsed_ms":1,"rss_mib":0,"message":"skipping shader cache"}"#
        ),
        Some(Hint::Warning("skipping shader cache".into()))
    );
    assert_eq!(
        parse_jsonl_event_line(
            r#"{"phase":"error","step":"probe","done":0,"total":0,"elapsed_ms":1,"rss_mib":0,"error_code":"missing_keys","message":"no prod.keys found"}"#
        ),
        Some(Hint::Problem("no prod.keys found".into()))
    );
    assert_eq!(
        parse_jsonl_event_line(
            r#"{"phase":"error","step":"fail","done":0,"total":0,"elapsed_ms":1,"rss_mib":0,"error_code":"bad_nup"}"#
        ),
        Some(Hint::Problem("bad_nup".into()))
    );
    assert_eq!(
        parse_jsonl_event_line(
            r#"{"phase":"pack","step":"ready","done":0,"total":0,"elapsed_ms":9,"rss_mib":0,"pack_path":"/out/android-pack","title_id":"0100000000010000"}"#
        ),
        Some(Hint::PackOut("/out/android-pack".into()))
    );
    assert_eq!(
        parse_jsonl_event_line(
            r#"{"phase":"done","step":"complete","done":0,"total":0,"elapsed_ms":99,"rss_mib":0,"pack_path":"/out/android-pack","title_id":"0100000000010000"}"#
        ),
        Some(Hint::Done {
            pack_path: "/out/android-pack".into(),
            title_id: "0100000000010000".into()
        })
    );
    assert_eq!(parse_jsonl_event_line("plain log noise"), None);
    assert_eq!(parse_jsonl_event_line(""), None);
    assert_eq!(parse_jsonl_event_line("{not valid json"), None);
    assert_eq!(
        parse_jsonl_event_line(r#"{"ok":true,"dry_run":false}"#),
        None
    );
}

#[test]
fn find_artifact_prefers_host_os_name_across_subdirs() {
    let t = Temp::new();
    let p = Packer {
        python: "python".into(),
        repo: t.0.clone(),
    };
    let exe = put(&t.0.join("tools/peanuts-pack.exe"), b"MZ");
    let elf = put(&t.0.join("bin/peanuts-pack"), b"\x7fELF");
    if cfg!(windows) {
        assert_eq!(p.native_binary(), Some(exe));
    } else {
        assert_eq!(p.native_binary(), Some(elf));
    }
}

#[test]
fn collect_can_build_env_flags_filters_known_keys() {
    let got = collect_can_build_env_flags([
        ("UNRELATED".into(), "1".into()),
        ("PN_RUST_SPLIT".into(), "0".into()),
        ("DM_PATCH_VARIANT".into(), "alt".into()),
        ("DM_GLSLC_CAPTURE".into(), "1".into()),
        ("PATH".into(), "/usr/bin".into()),
    ]);
    assert_eq!(
        got,
        vec![
            ("DM_GLSLC_CAPTURE".into(), "1".into()),
            ("DM_PATCH_VARIANT".into(), "alt".into()),
            ("PN_RUST_SPLIT".into(), "0".into()),
        ]
    );
}

#[test]
fn multi_program_game_detection_checks_extra_and_nup_header() {
    let t = Temp::new();
    let mut g = Game::default();
    assert!(!is_multi_program_game(&g, Path::new("x.nsp")));

    g.extra
        .insert("titles".into(), serde_json::json!(["01", "02"]));
    assert!(is_multi_program_game(&g, Path::new("x.nsp")));
    g.extra.clear();

    g.extra.insert("programs".into(), serde_json::json!(2));
    assert!(is_multi_program_game(&g, Path::new("x.nup")));
    g.extra.clear();

    // Build a minimal valid NUP superblock + TOC header + package records helper.
    let make_nup = |name: &str, pkgs: &[(u64, u8)]| {
        let mut buf = vec![0u8; 0x80 + 0x30 + pkgs.len() * 0x40];
        buf[0..4].copy_from_slice(b"NUP\x01");
        buf[8..16].copy_from_slice(&0x80u64.to_le_bytes());
        buf[72..76].copy_from_slice(&(pkgs.len() as u32).to_le_bytes());
        buf[0x80..0x84].copy_from_slice(b"TOC\x01");
        for (i, &(tid, kind)) in pkgs.iter().enumerate() {
            let off = 0x80 + 0x30 + i * 0x40;
            buf[off..off + 8].copy_from_slice(&tid.to_le_bytes());
            buf[off + 24] = kind;
        }
        put(&t.0.join(name), &buf)
    };

    // Base + Update of same title (both low nibble 0) is single-program.
    let single = make_nup(
        "single.nup",
        &[(0x0100_0000_0001_0000, 0), (0x0100_0000_0001_0800, 1)],
    );
    assert!(!is_multi_program_game(&g, &single));

    // Base + Update + DLC (kind 2 with nibble 1 ignored) is still single-program.
    let with_dlc = make_nup(
        "with_dlc.nup",
        &[
            (0x0100_0000_0001_0000, 0),
            (0x0100_0000_0001_0800, 1),
            (0x0100_0000_0001_1001, 2),
        ],
    );
    assert!(!is_multi_program_game(&g, &with_dlc));

    // Base (nibble 0) + Update-only extra program (kind 1, nibble 1) is multi-program.
    let update_extra_prog = make_nup(
        "update_extra_prog.nup",
        &[(0x0100_0000_0001_0000, 0), (0x0100_0000_0001_0801, 1)],
    );
    assert!(is_multi_program_game(&g, &update_extra_prog));

    // Two distinct Base records is multi-program.
    let multi = make_nup(
        "multi.nup",
        &[(0x0100_0000_0001_0000, 0), (0x0100_0000_0002_0000, 0)],
    );
    assert!(is_multi_program_game(&g, &multi));
}
