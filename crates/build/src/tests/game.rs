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
        ..Packer::default()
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
        ..Packer::default()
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
            ..Packer::default()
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
        Some(Hint::PackOut(
            "C:\\games\\0100-work\\android-pack".into(),
            String::new()
        ))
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
    // the packer's own steps; a build with kits puts theirs in front (builder.rs)
    assert_eq!(steps, ["import", "code", "find", "make", "finish", "copy"]);
    let mut with_kits = steps.clone();
    with_kits.splice(0..0, KIT_STEPS);
    assert_eq!(with_kits, STEPS.iter().map(|s| s.0).collect::<Vec<_>>());
    let seen: Vec<f64> = with_kits
        .iter()
        .flat_map(|s| [0.0, 0.5, 1.0].map(|f| overall_fraction(&with_kits, s, f)))
        .collect();
    assert!(seen.windows(2).all(|w| w[0] <= w[1]));
    assert_eq!((seen[0], *seen.last().unwrap()), (0.0, 1.0));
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
    let of = |line: &str| explain_problem(&["C: may be too small".into(), line.into()]);
    assert_eq!(
        of("D:/a.nsp: no ticket for its rights id 0100").0,
        "A game file has no ticket"
    );
    assert_eq!(
        of("[RED] pack_android.py failed (exit code 1)").0,
        "The build did not finish",
        "a warning is not why it stopped"
    );
    let kit = of("[RED] patch_nso.py ended with exit code 2 on main: no match for hook 3");
    assert_eq!(kit.0, "The build kit does not fit this game");
    assert!(kit.1.contains("did not go in: main: no match for hook 3."));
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

/// The head and two rows of a signed kit index as the kits release has them (0.1.11's Tomodachi Life row, cut after its builds),
/// a game with a version without a word, and rows that are not well formed.
const INDEX: &str = "# build kit index\tformat 1\tapp 0.1.11
010051F0207B2000\tTomodachi Life: Living the Dream\t14469\t251def847dfc\t262144 @1.0.4 main=b39fef373fb12154385d012aab3bc99e sdk=651781821e2c2e0b2bdfe905e8676f56\t\tsubmission
0100000000010000\tSample: Game\t27984\te7245139bf37\t393216 @1.4.1 main=b4;65536 main=82;x @1.0 main=00
0100000000010000BAD\tCut\t1\t2\t65536 @1.0.1
0100000000020000\tToo short\t1
";

#[test]
fn the_kit_index_names_each_game_and_the_versions_its_kit_builds() {
    assert_eq!(
        parse_index(INDEX, "0.1.10"),
        None,
        "another version's index"
    );
    assert_eq!(
        parse_index("# build kits\tformat 1\tapp 0.1.11\n", "0.1.11"),
        None
    );
    let games = parse_index(INDEX, "0.1.11").unwrap();
    assert_eq!(
        games.keys().collect::<Vec<_>>(),
        ["0100000000010000", "010051F0207B2000"]
    );
    let tomodachi = &games["010051F0207B2000"];
    assert_eq!(tomodachi.name, "Tomodachi Life: Living the Dream");
    assert_eq!(
        tomodachi.builds.iter().collect::<Vec<_>>(),
        [(&262144, &"1.0.4".to_string())]
    );
    // a version without its word is named by its number, a build that is no number is left out
    assert_eq!(
        games[ONE]
            .builds
            .iter()
            .map(|(n, v)| (*n, v.as_str()))
            .collect::<Vec<_>>(),
        [(393216, "1.4.1"), (65536, "v65536")]
    );
}

#[test]
fn a_release_reads_its_games_from_the_kit_index_and_asks_for_it_first() {
    let titles = parse_probe(PROBE);
    let t = Temp::new();
    // the packer kit's own table says otherwise: in a release the index counts
    put(
        &t.0.join("dm/games").join(ONE).join("game.tsv"),
        b"build\tv1\t0.9\tmain=00\n",
    );
    let mut p = packer(&t.0);
    p.tables = Tables::Index(None);
    let unknown = p.describe_game(&titles);
    assert_eq!(
        unknown.support.support, "kits",
        "no index yet: not known, not unsupported"
    );
    assert_eq!(unknown.version, "v393216");
    assert!(p.list_games().is_empty());
    p.tables = Tables::Index(Some(std::sync::Arc::new(
        parse_index(INDEX, "0.1.11").unwrap(),
    )));
    let got = p.describe_game(&titles);
    assert_eq!(
        (got.version.as_str(), got.support.support.as_str()),
        ("1.4.1", "ready")
    );
    assert_eq!(p.support(ONE, Some(1)).support, "version");
    assert_eq!(
        p.support(&ONE.to_lowercase(), Some(393216)).support,
        "ready"
    );
    assert_eq!(
        p.support("0100000000030000", Some(0)).support,
        "profile",
        "a game the index does not have"
    );
    assert_eq!(
        p.list_games(),
        [
            ProfileGame {
                app: ONE.into(),
                name: "Sample: Game".into(),
                versions: "1.4.1, v65536".into()
            },
            ProfileGame {
                app: "010051F0207B2000".into(),
                name: "Tomodachi Life: Living the Dream".into(),
                versions: "1.0.4".into()
            },
        ]
    );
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
fn the_game_s_pc_build_tsv_says_whether_its_shaders_need_the_oodle_worker() {
    // Peanuts Native 0.2.0 on: pc_build() reads dm/games/<title ID>/pc_build.tsv (oodle, unreal or refuse)
    let t = Temp::new();
    let p = packer(&t.0);
    put(
        &p.script(),
        b"def pc_build(app): return ({'0100A00000000000': 'oodle', '0100B00000000000': 'unreal'}.get(app), '')\ndef check_device_steps(app): pass\n",
    );
    let here = std::env::var("DM_OODLE_OOZ").unwrap_or_default().is_empty() && cfg!(windows);
    assert_eq!(!p.phone_only_reason("0100A00000000000").is_empty(), here);
    assert_eq!(p.phone_only_reason("0100B00000000000"), "");
    assert_eq!(p.phone_only_reason("0100C00000000000"), "");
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
            ..Packer::default()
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
fn tool_env_finds_the_linux_kits_dotnet() {
    // the Linux packer kit: env/bin/python3, .NET in env/lib/dotnet (docs/plan/linux.md)
    let t = Temp::new();
    let dotnet = t.0.join("env").join("lib").join("dotnet");
    std::fs::create_dir_all(&dotnet).unwrap();
    let py = put(&t.0.join("env").join("bin").join("python3"), b"");
    let env = tool_env(
        &Packer {
            python: py,
            repo: t.0.join("upstream"),
            ..Packer::default()
        },
        None,
        [("PATH".to_string(), "/usr/bin".to_string())],
    );
    assert_eq!(env["DOTNET_ROOT"], s(&dotnet));
    let sep = if cfg!(windows) { ';' } else { ':' };
    assert!(env["PATH"].split(sep).any(|p| p == s(&dotnet)));
    assert!(
        env["PATH"]
            .split(sep)
            .any(|p| p == s(&t.0.join("env").join("bin")))
    );
}

#[test]
fn tool_env_names_what_the_kit_brings_ready_made() {
    let t = Temp::new();
    let ext = if cfg!(windows) { "dll" } else { "so" };
    let passes = put(&t.0.join("native").join(format!("libdmsh_spvn.{ext}")), b"");
    put(&t.0.join("native").join("libSPIRV-Tools-shared.so"), b"");
    let env = tool_env(
        &Packer {
            python: t.0.join("env").join("python.exe"),
            repo: t.0.join("upstream"),
            ..Packer::default()
        },
        None,
        [("SPIRV_VAL".to_string(), "mine".to_string())],
    );
    assert_eq!(env["DMSH_VK_SPVN"], s(&passes));
    assert_eq!(env["SPIRV_VAL"], "mine"); // the user's own stays
    assert!(!env.contains_key("DM_REWRITE_NATIVE")); // an older kit without it
}

#[test]
fn a_nup_says_its_game_inside_when_its_name_does_not() {
    let t = Temp::new();
    let package = |title: u64, version: u32, kind: u8| {
        let mut p = [0u8; 0x40];
        p[..8].copy_from_slice(&title.to_le_bytes());
        p[0x14..0x18].copy_from_slice(&version.to_le_bytes());
        p[0x18] = kind;
        p
    };
    let mut nup = vec![0u8; 0x80 + 0x30];
    nup[..4].copy_from_slice(b"NUP\x01");
    nup[0x08] = 0x80;
    nup[0x48] = 3;
    nup.extend(package(0x0100000000010000, 0, 0));
    nup.extend(package(0x0100000000010800, 393216, 1));
    nup.extend(package(0x0100000000011001, 9, 2)); // an add-on
    let file = put(&t.0.join("SUPER MARIO ODYSSEY.nup"), &nup);
    assert_eq!(
        nup_inside(&file),
        Some(("0100000000010000".to_string(), 393216))
    );
    let args = BuildArgs {
        inputs: vec![s(&file)],
        output: s(&t.0.join("out")),
        ..BuildArgs::default()
    };
    let cmd = build_command(&Packer::default(), &args).unwrap();
    let pack = t.0.join("out/0100000000010000-work/android-pack");
    assert_eq!(
        PathBuf::from(&cmd[cmd.iter().position(|c| c == "--out").unwrap() + 1]),
        pack
    );
    nup.truncate(0x80 + 0x30 + 0x40); // a copy cut off
    assert_eq!(nup_inside(&put(&t.0.join("cut.nup"), &nup)), None);
    assert_eq!(nup_inside(&put(&t.0.join("other.nup"), b"NUP")), None);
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
            ..Packer::default()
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
fn a_tool_never_starts_in_a_folder_that_is_not_there() {
    let t = Temp::new();
    let gone = t.0.join("packer").join("upstream");
    let cmd = [s(&python()), "-c".into(), "print(1)".into()];
    let job = Job::start(&cmd, &gone, &BTreeMap::new());
    assert_eq!(
        job.events.iter().collect::<Vec<_>>(),
        [
            JobEvent::Line(format!(
                "[ERROR] the folder it runs in is missing: {}",
                gone.display()
            )),
            JobEvent::Done(-1)
        ]
    );
}

#[test]
fn profiles_and_games_are_read_in_either_layout() {
    let titles = parse_probe(PROBE);
    let tsv = b"name\tSAMPLE\nbuild\tv393216\t1.4.1\tmain=00\nbuild\tv65536\t?\tmain=01\n";
    let mut hashes = Vec::new();
    for (layout, games_dir) in [("0.2.x", "dm/games"), ("B", "games")] {
        let t = Temp::new();
        let repo = t.0.join(layout);
        put(&repo.join(games_dir).join(ONE).join("game.tsv"), tsv);
        put(
            &repo.join(games_dir).join(ONE).join("shader_map.tsv"),
            b"a\tb\n",
        );
        let p = packer(&repo);
        assert_eq!(
            p.describe_game(&titles).support.support,
            "ready",
            "{layout}"
        );
        assert_eq!(
            p.list_games(),
            [ProfileGame {
                app: ONE.into(),
                name: "SAMPLE".into(),
                versions: "1.4.1, v65536".into()
            }],
            "{layout}"
        );
        let h = crate::library::profile_hash(&repo, ONE);
        assert!(!h.is_empty(), "{layout}");
        hashes.push(h);
    }
    assert_eq!(
        hashes[0], hashes[1],
        "same profile files give the same hash in both layouts"
    );
}

#[test]
fn indexed_game_without_builds_is_ready_until_pnk_is_downloaded() {
    let t = Temp::new();
    let mut index = std::collections::BTreeMap::new();
    index.insert(
        ONE.to_string(),
        Indexed {
            name: "SAMPLE".into(),
            ..Indexed::default()
        },
    );
    index.insert(
        "0100000000030000".to_string(),
        Indexed {
            name: "LATER".into(),
            waits: "0.2.4".into(),
            ..Indexed::default()
        },
    );
    let p = Packer {
        python: "python".into(),
        repo: t.0.clone(),
        tables: Tables::Index(Some(std::sync::Arc::new(index))),
        ..Packer::default()
    };
    assert_eq!(p.support(ONE, Some(0)).support, "ready");
    assert_eq!(p.support("0100000000000000", Some(0)).support, "profile");
    let later = p.support("0100000000030000", Some(0));
    assert_eq!(
        (later.support.as_str(), later.needs.as_str()),
        ("newer", "0.2.4")
    );
}

#[test]
fn a_collection_builds_the_games_in_it() {
    const APP: &str = "010090C022978000";
    let t = Temp::new();
    let game = |name: &str, builds: &[(u64, &str)], waits: &str| Indexed {
        name: name.into(),
        builds: builds.iter().map(|(n, v)| (*n, v.to_string())).collect(),
        waits: waits.into(),
        ..Indexed::default()
    };
    let packer = |waits: &str| {
        let games = [
            (
                "010090C022978001".to_string(),
                game("First", &[(0, "1.0.0")], ""),
            ),
            (
                "010090C022978003".to_string(),
                game("Third", &[(0, "1.0.0")], waits),
            ),
            (ONE.to_string(), game("Alone", &[(0, "1.0.0")], "")),
        ];
        Packer {
            repo: t.0.clone(),
            tables: Tables::Index(Some(std::sync::Arc::new(games.into()))),
            ..Packer::default()
        }
    };
    let s = packer("").support(APP, Some(0));
    let names: Vec<&str> = s.members.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(
        (s.support.as_str(), names),
        ("ready", vec!["First", "Third"])
    );
    assert_eq!(packer("0.2.4").support(APP, Some(0)).support, "newer");
    assert!(packer("").support(ONE, Some(0)).members.is_empty());
    assert!(
        packer("").members("010090C022978001").is_empty(),
        "a program is no collection"
    );

    // each pack says which game it is of
    assert_eq!(
        parse_progress_line(
            "pack:   D:/out/010090C022978003-work/android-pack  (010090C022978003)"
        ),
        Some(Hint::PackOut(
            "D:/out/010090C022978003-work/android-pack".into(),
            "010090C022978003".into()
        ))
    );
}

/// Says of the DLC what nximport_cli prints on stderr for it.
struct Told(&'static str);

impl Importer for Told {
    fn probe(&self, _keys: &str, files: &[String]) -> String {
        let mut text = probe_text(
            &files
                .iter()
                .filter(|f| !f.contains("dlc"))
                .map(|f| title(f, ONE, ONE, "base", 0, "Game"))
                .collect::<Vec<_>>(),
        );
        for f in files.iter().filter(|f| f.contains("dlc")) {
            text += &format!("{f}: {}\n", self.0.replace("{f}", f));
        }
        text
    }

    fn icon(&self, _keys: &str, _file: &str, _app: &str, _out: &Path) -> bool {
        false
    }
}

#[test]
fn a_kits_settings_go_into_the_pack_when_the_packer_takes_them() {
    let t = Temp::new();
    let p = packer(&t.0);
    put(&t.0.join("scripts/peanuts_build.py"), b"");
    let pack = t.0.join("scripts/pack_android.py");
    put(&pack, b"ap.add_argument('--own-profile')");
    assert!(!p.own_profile(ONE), "no .pnk kit was placed");
    std::fs::create_dir_all(t.0.join("games").join(format!("{ONE}.pnk-base"))).unwrap();
    assert!(p.own_profile(ONE));
    put(&pack, b"ap.add_argument('--made-by')"); // 0.2.2: it refuses the option
    assert!(!p.own_profile(ONE));

    let args = BuildArgs {
        inputs: vec!["game.nsp".into()],
        own_profile: true,
        ..BuildArgs::default()
    };
    let cmd = build_command(&p, &args).unwrap();
    assert_eq!(cmd[cmd.len() - 2..], ["--", "--own-profile"]);
}

#[test]
fn a_file_that_cannot_be_read_says_the_importers_reason() {
    let t = Temp::new();
    let dlc = s(&put(&t.0.join("dlc.nsp"), b""));
    let base = s(&put(&t.0.join("base.nsp"), b""));
    let game = Game {
        app: ONE.into(),
        ..Game::default()
    };
    let why = |told: &'static str| {
        let (read, unread) = probe_told(&Told(told), std::slice::from_ref(&dlc), "prod.keys");
        judge_added(&read, &unread, std::slice::from_ref(&dlc), &game).1
    };
    assert_eq!(
        why("cannot open {f}: Permission denied"),
        ["dlc.nsp could not be read: cannot open dlc.nsp: Permission denied."]
    );
    assert_eq!(
        why("no titlekek_10 in your keys"),
        ["dlc.nsp could not be read: no titlekek_10 in your keys. Check that prod.keys fits it."]
    );

    // picked together with its game: the game is there, and the DLC is not left out without a word
    let packer = Packer::default();
    let reader = Reader {
        packer: &packer,
        importer: Some(&Told("{f}: too small")),
        keys: "prod.keys",
        covers: &t.0,
    };
    let found = reader.inspect(&[base, dlc.clone()]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].problem, None);
    assert_eq!(
        found[0].unread,
        ["dlc.nsp could not be read: dlc.nsp: too small."]
    );
    let alone = reader.inspect(std::slice::from_ref(&dlc));
    assert_eq!(
        alone[0].problem.as_ref().map(|p| p.1.as_str()),
        Some("dlc.nsp could not be read: dlc.nsp: too small.")
    );
    assert!(!alone[0].need_keys); // other keys would not help
}

#[test]
fn is_picture_checks_only_the_png_header() {
    let t = Temp::new();
    let png = put(&t.0.join("ok.png"), b"\x89PNG\r\n\x1a\nrest");
    let short = put(&t.0.join("short.png"), b"\x89PNG");
    let jpg = put(&t.0.join("not.jpg"), b"\xff\xd8\xff\xe0\x00\x10JFIF");
    assert!(is_picture(&png));
    assert!(!is_picture(&short));
    assert!(!is_picture(&jpg));
    assert!(!is_picture(&t.0.join("missing.png")));
}
