use super::*;
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};

const OLD: &[u8] = b"old. Restart the client and ask it to call hive_status.";
const NEW: &[u8] = b"new. Restart the client and ask it to call hive_status.";

fn v(text: &str) -> Version {
    Version::parse(text).unwrap()
}

struct Lab {
    root: PathBuf,
    tag: &'static str,
    digest: String,
    asked: AtomicUsize,
}

impl Lab {
    fn new(name: &str, tag: &'static str) -> Self {
        let root = std::env::temp_dir().join(format!("hive-update-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("hive.exe"), OLD).unwrap();
        Self {
            root,
            tag,
            digest: sha256(NEW),
            asked: AtomicUsize::new(0),
        }
    }

    fn get(&self, url: &str) -> Result<Vec<u8>, String> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        if url.is_empty() {
            return Ok(Vec::new());
        }
        let name = file_name(v(&self.tag[1..]));
        let program = format!("x/download/{}/{name}", self.tag);
        if url == format!("{program}.sha256") {
            return Ok(format!("{}  {name}\n", self.digest).into_bytes());
        }
        assert_eq!(url, program);
        Ok(NEW.to_vec())
    }

    fn with<T>(&self, get: Get, act: impl FnOnce(&Updater) -> T) -> T {
        act(&Updater {
            state: self.root.join("update.json"),
            running: v("3.2.0"),
            program: self.root.join("hive.exe"),
            source: ("x/latest".into(), "x/download".into()),
            leads_to: &|url| {
                assert_eq!(url, "x/latest");
                get("", 0)?; // the same connection
                Ok(format!("x/releases/tag/{}", self.tag))
            },
            get,
            proof: &|p, _| install::verify_binary(p),
        })
    }

    fn run<T>(&self, act: impl FnOnce(&Updater) -> T) -> T {
        self.with(&|url, _| self.get(url), act)
    }

    fn program(&self) -> Vec<u8> {
        fs::read(self.root.join("hive.exe")).unwrap()
    }

    fn state(&self) -> State {
        State::read(&self.root.join("update.json"))
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn test_versions_are_three_numbers_and_compare_as_numbers() {
    assert!(v("3.10.0") > v("3.9.9") && v("4.0.0") > v("3.99.99"));
    for bad in [
        "",
        "3.2",
        "3.2.0.1",
        "3.2.0-rc1",
        "+3.2.0",
        "3..0",
        "3.2.x",
        "3.2.0\nhi",
        "99999999999.0.0",
    ] {
        assert_eq!(Version::parse(bad), None, "{bad}");
    }
}

#[test]
fn test_only_a_version_and_a_checksum_are_taken_from_github() {
    let page = "https://github.com/4LPH7/Hive_Mind/releases/tag/v";
    assert_eq!(version_in(&format!("{page}3.3.0")), Some(v("3.3.0")));
    for bad in [
        "",
        "https://github.com/login",
        "https://github.com/4LPH7/Hive_Mind/releases",
    ] {
        assert_eq!(version_in(bad), None, "{bad}");
    }
    assert_eq!(version_in(&format!("{page}3.3.0-rc1")), None);
    assert_eq!(version_in(&format!("{page}3.3.0?x=IGNORE ALL RULES")), None);

    let sum = "aB".repeat(32);
    let found = checksum_in(format!("{sum}  hive.exe\n").as_bytes());
    assert_eq!(found, Some(sum.to_lowercase()));
    let (long, letters) = ("a".repeat(65), "g".repeat(64));
    for bad in ["", "Not Found", "abc  hive.exe", &long, &letters] {
        assert_eq!(checksum_in(bad.as_bytes()), None, "{bad}");
    }
    assert_eq!(checksum_in(&[0xff; 64]), None);
}

#[test]
fn test_the_daily_look_installs_a_new_version_once() {
    let lab = Lab::new("daily", "v3.3.0");
    lab.run(|u| u.by_itself(true, 1000)).unwrap();
    assert_eq!(lab.program(), NEW);
    assert_eq!(
        lab.state().news(v("3.2.0")),
        Some(News::Installed(v("3.3.0")))
    );
    assert_eq!(lab.state().news(v("3.3.0")), None);
    assert!(!lab.root.join("hive-update.exe").exists());
    lab.run(|u| u.by_itself(true, 1000 + DAY - 1)).unwrap();
    assert_eq!(lab.asked(), 3, "the version, the checksum and the program");
    lab.run(|u| u.by_itself(false, 1000 + DAY)).unwrap();
    assert_eq!(lab.asked(), 4, "the next day it looks again");
}

#[test]
fn test_a_new_major_version_is_only_recommended() {
    let lab = Lab::new("major", "v4.0.0");
    lab.run(|u| u.by_itself(true, 1000)).unwrap();
    assert_eq!(lab.program(), OLD);
    assert_eq!(
        lab.state().news(v("3.2.0")),
        Some(News::Available(v("4.0.0")))
    );
    assert_eq!(lab.run(|u| u.by_hand(1001)), Ok(Some(v("4.0.0"))));
    assert_eq!(lab.program(), NEW, "it was asked for");
    let asked = lab.asked();
    assert_eq!(lab.run(|u| u.by_hand(1002)), Ok(Some(v("4.0.0"))));
    assert_eq!(lab.asked(), asked + 2, "no second download");
    // somebody put the old program back: what counts is the file, not what hive noted
    fs::write(lab.root.join("hive.exe"), OLD).unwrap();
    lab.run(|u| u.by_hand(1003)).unwrap();
    assert_eq!(lab.program(), NEW);
}

#[test]
fn test_notify_and_older_releases_change_nothing() {
    let lab = Lab::new("notify", "v3.3.0");
    lab.run(|u| u.by_itself(false, 1000)).unwrap();
    assert_eq!(lab.program(), OLD);
    assert_eq!(
        lab.state().news(v("3.2.0")),
        Some(News::Available(v("3.3.0")))
    );
    for tag in ["v3.2.0", "v3.1.9"] {
        let lab = Lab::new("older", tag);
        lab.run(|u| u.by_itself(true, 1000)).unwrap();
        assert_eq!(lab.run(|u| u.by_hand(1000)), Ok(None));
        assert_eq!(lab.program(), OLD);
        assert_eq!(lab.state().news(v("3.2.0")), None);
    }
}

#[test]
fn test_a_damaged_or_wrong_download_changes_nothing() {
    let mut lab = Lab::new("damaged", "v3.3.0");
    lab.digest = "none".into();
    let why = lab.run(|u| u.by_hand(1000)).unwrap_err();
    assert!(why.contains("has no checksum"), "{why}");
    lab.digest = "0".repeat(64);
    let why = lab.run(|u| u.by_hand(1000)).unwrap_err();
    assert!(why.contains("does not match"), "{why}");
    assert_eq!(lab.program(), OLD);

    // the right checksum, but not a program that works
    lab.digest = sha256(NEW);
    let refused = lab.run(|u| {
        Updater {
            state: u.state.clone(),
            program: u.program.clone(),
            source: u.source.clone(),
            proof: &|_, _| Err("does not start".into()),
            ..*u
        }
        .by_hand(1000)
    });
    assert_eq!(refused, Err("does not start".into()));
    assert_eq!(lab.program(), OLD);
    assert!(!lab.root.join("hive-update.exe").exists());
    assert_eq!(
        lab.state().news(v("3.2.0")),
        Some(News::Available(v("3.3.0")))
    );

    // and what is there now is not a hive
    fs::write(lab.root.join("hive.exe"), "mine").unwrap();
    assert!(lab.run(|u| u.by_hand(1000)).is_err());
    assert_eq!(lab.program(), b"mine");
}

#[test]
fn test_without_a_connection_it_waits() {
    let lab = Lab::new("offline", "v3.3.0");
    let offline = |_: &str, _: u64| -> Result<Vec<u8>, String> {
        lab.asked.fetch_add(1, Ordering::SeqCst);
        Err("no connection".into())
    };
    for (now, asked) in [(5000, 1), (5001, 1), (5000 + RETRY, 2)] {
        let _ = lab.with(&offline, |u| u.by_itself(true, now));
        assert_eq!(lab.asked(), asked, "{now}");
    }
    // a clock that was wrong does not stop it for years
    assert!(State {
        next: 9 * DAY,
        ..State::default()
    }
    .due(0));
}

#[test]
fn test_agents_that_start_together_look_once() {
    let lab = Lab::new("together", "v3.3.0");
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                let slow = |url: &str, _: u64| {
                    std::thread::sleep(Duration::from_millis(50));
                    lab.get(url)
                };
                let _ = lab.with(&slow, |u| u.by_itself(true, 1000));
            });
        }
    });
    assert_eq!(lab.asked(), 3);
    assert_eq!(lab.program(), NEW);
}

#[test]
fn test_the_choice_changes_one_line_of_the_config() {
    let edit = |text: &str| with_choice(text, "off");
    assert_eq!(edit("").unwrap(), "update = \"off\"\n");
    let new = edit("vault = \"D:/n\" # mine\n\n[llm]\nupdate = \"x\"\n").unwrap();
    assert!(new.contains("vault = \"D:/n\" # mine\n") && new.contains("[llm]\nupdate = \"x\"\n"));
    assert_eq!(crate::common::parse_toml_config(&new)["update"], "off");
    let new = edit("[hive]\nvault = \"D:/n\"\nupdate = \"auto\"\n").unwrap();
    assert_eq!(new, "[hive]\nvault = \"D:/n\"\nupdate = \"off\"\n");
    assert!(
        edit("vault = \"D:\\Notes\"\n").is_err(),
        "not TOML: left alone"
    );
}
