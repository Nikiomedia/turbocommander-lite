//! Tests der Dateioperationen gegen echte temporäre Ordner.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::ops::{Answer, Jobs, Request, Source, Undo};
use crate::vfs::{Bus, Location, Msg};

pub fn test_bus() -> (Bus, mpsc::Receiver<Msg>) {
    let (tx, rx) = mpsc::channel();
    (Bus::new(tx, eframe::egui::Context::default()), rx)
}

pub fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tc-test-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Führt eine Aufgabe bis zum Ende aus und beantwortet Konflikte mit `answer`.
pub fn run(req: Request, answer: Option<Answer>) -> Vec<String> {
    run_recorded(req, answer).0
}

/// Wie `run`; liefert zusätzlich, was die Aufgabe zum Zurücknehmen festgehalten hat.
pub fn run_recorded(req: Request, answer: Option<Answer>) -> (Vec<String>, Vec<crate::ops::Undo>) {
    let (bus, _rx) = test_bus();
    let mut jobs = Jobs::default();
    let id = jobs.start(req, &bus);
    let start = Instant::now();
    loop {
        let job = jobs.get(id).unwrap();
        if job.shared.finished.load(Relaxed) {
            return (job.shared.errors.lock().unwrap().clone(), job.shared.undo.lock().unwrap().clone());
        }
        if jobs.pending_conflict().is_some() {
            job.shared.respond(answer.expect("unerwarteter Konflikt"));
        }
        assert!(start.elapsed() < Duration::from_secs(60), "Aufgabe hängt");
        std::thread::sleep(Duration::from_millis(3));
    }
}

pub fn source(dir: &Path, name: &str) -> Source {
    let meta = fs::metadata(dir.join(name)).unwrap();
    Source { dir: Location::Local(dir.to_path_buf()), name: name.to_owned(), is_dir: meta.is_dir(), size: meta.len() }
}

/// Legt einen kleinen Baum an: a.txt, groß.bin (1,5 MB), sub/b.txt, sub/tief/c.txt, leer/
pub fn make_tree(root: &Path) {
    fs::create_dir_all(root.join("sub/tief")).unwrap();
    fs::create_dir_all(root.join("leer")).unwrap();
    fs::write(root.join("a.txt"), "Hallo Welt äöü").unwrap();
    let big: Vec<u8> = (0..1_500_000u32).map(|i| (i.wrapping_mul(2654435761) >> 24) as u8).collect();
    fs::write(root.join("groß.bin"), big).unwrap();
    fs::write(root.join("sub/b.txt"), "b").unwrap();
    fs::write(root.join("sub/tief/c.txt"), "ccc").unwrap();
}

pub fn assert_same_tree(a: &Path, b: &Path) {
    for name in ["a.txt", "groß.bin", "sub/b.txt", "sub/tief/c.txt"] {
        assert_eq!(fs::read(a.join(name)).unwrap(), fs::read(b.join(name)).unwrap(), "{name} weicht ab");
    }
    assert!(b.join("leer").is_dir(), "leerer Ordner fehlt");
}

#[test]
fn copy_tree_keeps_content_and_times() {
    let base = temp_dir("copy");
    make_tree(&base.join("quelle"));
    fs::create_dir_all(base.join("ziel")).unwrap();
    let errors = run(
        Request::Transfer { sources: vec![source(&base, "quelle")], dest: Location::Local(base.join("ziel")), mv: false },
        None,
    );
    assert!(errors.is_empty(), "{errors:?}");
    assert_same_tree(&base.join("quelle"), &base.join("ziel/quelle"));
    let t1 = fs::metadata(base.join("quelle/a.txt")).unwrap().modified().unwrap();
    let t2 = fs::metadata(base.join("ziel/quelle/a.txt")).unwrap().modified().unwrap();
    assert_eq!(t1, t2, "Änderungsdatum ging verloren");
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn move_removes_source() {
    let base = temp_dir("move");
    make_tree(&base.join("quelle"));
    fs::create_dir_all(base.join("ziel")).unwrap();
    let errors = run(
        Request::Transfer { sources: vec![source(&base, "quelle")], dest: Location::Local(base.join("ziel")), mv: true },
        None,
    );
    assert!(errors.is_empty(), "{errors:?}");
    assert!(!base.join("quelle").exists());
    assert!(base.join("ziel/quelle/sub/tief/c.txt").is_file());
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn move_onto_existing_merges_and_cleans_up() {
    // Ziel existiert schon: kein schnelles Umbenennen möglich, also Datei für Datei.
    let base = temp_dir("merge");
    make_tree(&base.join("quelle"));
    fs::create_dir_all(base.join("ziel/quelle/sub")).unwrap();
    fs::write(base.join("ziel/quelle/a.txt"), "alt").unwrap();
    fs::write(base.join("ziel/quelle/sub/nur-im-ziel.txt"), "bleibt").unwrap();
    let errors = run(
        Request::Transfer { sources: vec![source(&base, "quelle")], dest: Location::Local(base.join("ziel")), mv: true },
        Some(Answer::Overwrite),
    );
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(fs::read_to_string(base.join("ziel/quelle/a.txt")).unwrap(), "Hallo Welt äöü");
    assert_eq!(fs::read_to_string(base.join("ziel/quelle/sub/nur-im-ziel.txt")).unwrap(), "bleibt");
    assert!(!base.join("quelle").exists(), "Quelle wurde nicht aufgeräumt");
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn conflict_skip_keeps_both_sides() {
    let base = temp_dir("skip");
    fs::create_dir_all(base.join("von")).unwrap();
    fs::create_dir_all(base.join("nach")).unwrap();
    fs::write(base.join("von/x.txt"), "neu").unwrap();
    fs::write(base.join("nach/x.txt"), "alt").unwrap();
    let errors = run(
        Request::Transfer { sources: vec![source(&base.join("von"), "x.txt")], dest: Location::Local(base.join("nach")), mv: true },
        Some(Answer::Skip),
    );
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(fs::read_to_string(base.join("nach/x.txt")).unwrap(), "alt");
    assert!(base.join("von/x.txt").exists(), "übersprungene Quelle darf beim Verschieben nicht verschwinden");
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn conflict_keep_both_makes_numbered_copy() {
    let base = temp_dir("both");
    fs::create_dir_all(base.join("von")).unwrap();
    fs::create_dir_all(base.join("nach")).unwrap();
    fs::write(base.join("von/x.txt"), "neu").unwrap();
    fs::write(base.join("nach/x.txt"), "alt").unwrap();
    let errors = run(
        Request::Transfer { sources: vec![source(&base.join("von"), "x.txt")], dest: Location::Local(base.join("nach")), mv: false },
        Some(Answer::KeepBoth),
    );
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(fs::read_to_string(base.join("nach/x.txt")).unwrap(), "alt");
    assert_eq!(fs::read_to_string(base.join("nach/x (2).txt")).unwrap(), "neu");
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn copy_within_same_folder_duplicates() {
    let base = temp_dir("dup");
    make_tree(&base.join("ordner"));
    fs::write(base.join("datei.txt"), "inhalt").unwrap();
    let errors = run(
        Request::Transfer {
            sources: vec![source(&base, "ordner"), source(&base, "datei.txt")],
            dest: Location::Local(base.clone()),
            mv: false,
        },
        None,
    );
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(fs::read_to_string(base.join("datei (2).txt")).unwrap(), "inhalt");
    assert_same_tree(&base.join("ordner"), &base.join("ordner (2)"));
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn copy_into_itself_is_refused() {
    let base = temp_dir("self");
    make_tree(&base.join("ordner"));
    let errors = run(
        Request::Transfer { sources: vec![source(&base, "ordner")], dest: Location::Local(base.join("ordner/sub")), mv: false },
        None,
    );
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains("innerhalb"), "{errors:?}");
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn delete_permanently() {
    let base = temp_dir("delete");
    make_tree(&base.join("ordner"));
    fs::write(base.join("datei.txt"), "x").unwrap();
    fs::write(base.join("bleibt.txt"), "x").unwrap();
    let errors = run(
        Request::Delete { sources: vec![source(&base, "ordner"), source(&base, "datei.txt")], permanent: true },
        None,
    );
    assert!(errors.is_empty(), "{errors:?}");
    assert!(!base.join("ordner").exists());
    assert!(!base.join("datei.txt").exists());
    assert!(base.join("bleibt.txt").exists());
    let _ = fs::remove_dir_all(&base);
}

/// Suchtreffer liegen in verschiedenen Ordnern – auch gleichnamige.
#[test]
fn delete_takes_each_item_from_its_own_folder() {
    let base = temp_dir("delete-folders");
    let (a, b) = (base.join("a"), base.join("b"));
    fs::create_dir_all(&a).unwrap();
    fs::create_dir_all(&b).unwrap();
    fs::write(a.join("eins.jpg"), "x").unwrap();
    fs::write(a.join("zwei.jpg"), "bleibt").unwrap();
    fs::write(b.join("zwei.jpg"), "weg").unwrap();
    let sources = vec![source(&a, "eins.jpg"), source(&b, "zwei.jpg")];
    let errors = run(Request::Delete { sources, permanent: true }, None);
    assert!(errors.is_empty(), "{errors:?}");
    assert!(!a.join("eins.jpg").exists() && !b.join("zwei.jpg").exists());
    assert_eq!(fs::read_to_string(a.join("zwei.jpg")).unwrap(), "bleibt");
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn pack_browse_and_extract() {
    let base = temp_dir("zip");
    make_tree(&base.join("ordner"));
    fs::write(base.join("einzeln.txt"), "solo").unwrap();
    let archive = base.join("paket.zip");
    let errors = run(
        Request::Pack { sources: vec![base.join("ordner"), base.join("einzeln.txt")], target: archive.clone() },
        None,
    );
    assert!(errors.is_empty(), "{errors:?}");
    assert!(archive.is_file());
    assert!(!base.join("paket.zip.teil").exists(), "Zwischendatei blieb liegen");

    // Als Ordner lesen
    let top = crate::archive::list(&archive, "").unwrap();
    let mut names: Vec<_> = top.entries.iter().map(|e| (e.name.clone(), e.is_dir)).collect();
    names.sort();
    assert_eq!(names, [("einzeln.txt".to_owned(), false), ("ordner".to_owned(), true)]);
    let sub = crate::archive::list(&archive, "ordner/sub").unwrap();
    let mut names: Vec<_> = sub.entries.iter().map(|e| e.name.clone()).collect();
    names.sort();
    assert_eq!(names, ["b.txt", "tief"]);
    assert!(crate::archive::list(&archive, "gibt/es/nicht").is_err());

    // Entpacken: ganzer Ordner und einzelne Datei aus einem Unterordner
    fs::create_dir_all(base.join("raus")).unwrap();
    let root = Location::Zip { archive: archive.clone(), inner: String::new() };
    let deep = Location::Zip { archive: archive.clone(), inner: "ordner/sub/tief".to_owned() };
    let errors = run(
        Request::Transfer {
            sources: vec![Source { dir: root, name: "ordner".to_owned(), is_dir: true, size: 0 }],
            dest: Location::Local(base.join("raus")),
            mv: false,
        },
        None,
    );
    assert!(errors.is_empty(), "{errors:?}");
    assert_same_tree(&base.join("ordner"), &base.join("raus/ordner"));
    let errors = run(
        Request::Transfer {
            sources: vec![Source { dir: deep, name: "c.txt".to_owned(), is_dir: false, size: 3 }],
            dest: Location::Local(base.join("raus")),
            mv: false,
        },
        None,
    );
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(fs::read_to_string(base.join("raus/c.txt")).unwrap(), "ccc");
    let _ = fs::remove_dir_all(&base);
}

/// Sammelt die Meldungen der Hintergrundprüfung, bis sie fertig ist.
fn empty_dirs_of(dir: &Path, show_hidden: bool) -> Vec<String> {
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    let (bus, rx) = test_bus();
    let mut dirs: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    dirs.sort();
    crate::vfs::spawn_empty_check(1, Location::Local(dir.to_path_buf()), dirs, show_hidden, bus, Arc::new(AtomicBool::new(false)));
    let mut found = Vec::new();
    loop {
        match rx.recv_timeout(Duration::from_secs(10)).expect("Prüfung meldet sich nicht") {
            Msg::EmptyDirs { names, done, .. } => {
                found.extend(names);
                if done {
                    found.sort();
                    return found;
                }
            }
            _ => {}
        }
    }
}

#[test]
fn empty_folders_are_detected() {
    let base = temp_dir("empty");
    fs::create_dir_all(base.join("leer")).unwrap();
    fs::create_dir_all(base.join("voll")).unwrap();
    fs::write(base.join("voll/datei.txt"), "x").unwrap();
    fs::create_dir_all(base.join("nur-unterordner/innen")).unwrap();
    fs::create_dir_all(base.join("nur-versteckt")).unwrap();
    let hidden = base.join("nur-versteckt/desktop.ini");
    fs::write(&hidden, "x").unwrap();
    std::process::Command::new("attrib").arg("+h").arg(&hidden).status().unwrap();

    // Versteckte Dateien werden nicht angezeigt: der Ordner wirkt leer.
    assert_eq!(empty_dirs_of(&base, false), ["leer", "nur-versteckt"]);
    // Werden sie angezeigt, ist er es nicht.
    assert_eq!(empty_dirs_of(&base, true), ["leer"]);
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn empty_folders_inside_zip_are_known() {
    let base = temp_dir("zipempty");
    make_tree(&base.join("ordner"));
    let archive = base.join("paket.zip");
    let errors = run(Request::Pack { sources: vec![base.join("ordner")], target: archive.clone() }, None);
    assert!(errors.is_empty(), "{errors:?}");
    let inside = crate::archive::list(&archive, "ordner").unwrap();
    assert_eq!(inside.empty_dirs, Some(vec!["leer".to_owned()]));
    let top = crate::archive::list(&archive, "").unwrap();
    assert_eq!(top.empty_dirs, Some(Vec::new()));
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn writing_into_zip_is_refused_clearly() {
    let base = temp_dir("zipro");
    fs::write(base.join("a.txt"), "a").unwrap();
    let errors = run(
        Request::Pack { sources: vec![base.join("a.txt")], target: base.join("z.zip") },
        None,
    );
    assert!(errors.is_empty(), "{errors:?}");
    let errors = run(
        Request::Transfer {
            sources: vec![source(&base, "a.txt")],
            dest: Location::Zip { archive: base.join("z.zip"), inner: String::new() },
            mv: false,
        },
        None,
    );
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains("ZIP"), "{errors:?}");
    let _ = fs::remove_dir_all(&base);
}

/// Räumt aus dem Papierkorb, was ein Test unterhalb von `base` hineingelegt hat.
fn purge_from_bin(base: &Path) {
    let Ok(items) = trash::os_limited::list() else { return };
    let ours: Vec<_> = items.into_iter().filter(|item| item.original_parent.starts_with(base)).collect();
    if !ours.is_empty() {
        let _ = trash::os_limited::purge_all(ours);
    }
}

#[test]
fn copy_can_be_undone_without_touching_older_files() {
    use crate::ops::Undo;
    let base = temp_dir("undo-copy");
    make_tree(&base.join("quelle"));
    // Im Ziel gibt es den Ordner schon, mit einer Datei, die das Kopieren ersetzt, und einer eigenen.
    fs::create_dir_all(base.join("ziel/quelle")).unwrap();
    fs::write(base.join("ziel/quelle/a.txt"), "alt").unwrap();
    fs::write(base.join("ziel/quelle/eigen.txt"), "bleibt").unwrap();
    let dest = Location::Local(base.join("ziel"));
    let copy = Request::Transfer { sources: vec![source(&base, "quelle")], dest: dest.clone(), mv: false };
    let (errors, records) = run_recorded(copy, Some(Answer::OverwriteAll));
    assert!(errors.is_empty(), "{errors:?}");
    let [Undo::Copied { files, dirs, replaced, .. }] = records.as_slice() else { panic!("Mitschrift: {records:?}") };
    let mut names: Vec<&str> = files.iter().map(|(rel, _)| rel.as_str()).collect();
    names.sort();
    assert_eq!(names, ["quelle/groß.bin", "quelle/sub/b.txt", "quelle/sub/tief/c.txt"]);
    assert_eq!(dirs, &["quelle/leer", "quelle/sub", "quelle/sub/tief"].map(String::from).to_vec());
    assert_eq!(*replaced, 1);
    assert!(records[0].describe().len() == 2);

    // Eine kopierte Datei wird danach bearbeitet: sie bleibt beim Zurücknehmen liegen.
    fs::write(base.join("ziel/quelle/sub/b.txt"), "inzwischen bearbeitet").unwrap();
    let errors = run(Request::Undo(records), None);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(!base.join("ziel/quelle/groß.bin").exists());
    assert!(!base.join("ziel/quelle/sub/tief").exists(), "leer gewordene, neu angelegte Ordner verschwinden");
    assert!(!base.join("ziel/quelle/leer").exists());
    assert_eq!(fs::read_to_string(base.join("ziel/quelle/sub/b.txt")).unwrap(), "inzwischen bearbeitet");
    assert_eq!(fs::read_to_string(base.join("ziel/quelle/a.txt")).unwrap(), "Hallo Welt äöü", "Ersetztes bleibt, wie es ist");
    assert_eq!(fs::read_to_string(base.join("ziel/quelle/eigen.txt")).unwrap(), "bleibt");
    assert!(base.join("quelle/groß.bin").is_file(), "die Quelle bleibt unberührt");
    purge_from_bin(&base);
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn move_can_be_undone() {
    use crate::ops::Undo;
    let base = temp_dir("undo-move");
    make_tree(&base.join("quelle"));
    fs::create_dir_all(base.join("ziel")).unwrap();
    let (here, dest) = (Location::Local(base.clone()), Location::Local(base.join("ziel")));

    // Ganzer Ordner auf demselben Laufwerk: wird umgehängt und wieder zurückgehängt.
    let (errors, records) = run_recorded(Request::Transfer { sources: vec![source(&base, "quelle")], dest: dest.clone(), mv: true }, None);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(records, [Undo::Moved { from: here.clone(), to: dest.clone(), files: vec![], dirs: vec![], whole: vec!["quelle".into()], replaced: 0 }]);
    assert!(!base.join("quelle").exists());
    let errors = run(Request::Undo(records), None);
    assert!(errors.is_empty(), "{errors:?}");
    assert!(!base.join("ziel/quelle").exists());
    assert!(base.join("quelle/sub/tief/c.txt").is_file());

    // In einen vorhandenen Ordner hinein: Datei für Datei, eine davon ersetzt eine vorhandene.
    fs::create_dir_all(base.join("ziel/quelle/sub")).unwrap();
    fs::write(base.join("ziel/quelle/a.txt"), "alt").unwrap();
    fs::write(base.join("ziel/quelle/eigen.txt"), "bleibt").unwrap();
    let merge = Request::Transfer { sources: vec![source(&base, "quelle")], dest: dest.clone(), mv: true };
    let (errors, records) = run_recorded(merge, Some(Answer::OverwriteAll));
    assert!(errors.is_empty(), "{errors:?}");
    let [Undo::Moved { files, dirs, whole, replaced, .. }] = records.as_slice() else { panic!("Mitschrift: {records:?}") };
    assert_eq!((files.len(), whole.len(), *replaced), (4, 0, 1));
    assert_eq!(dirs, &["quelle/leer", "quelle/sub/tief"].map(String::from).to_vec());
    assert!(!base.join("quelle").exists());
    let errors = run(Request::Undo(records), None);
    assert!(errors.is_empty(), "{errors:?}");
    for name in ["a.txt", "groß.bin", "sub/b.txt", "sub/tief/c.txt"] {
        assert!(base.join("quelle").join(name).is_file(), "{name} ist nicht zurück");
        assert!(!base.join("ziel/quelle").join(name).exists(), "{name} liegt noch im Ziel");
    }
    assert_eq!(fs::read_to_string(base.join("ziel/quelle/eigen.txt")).unwrap(), "bleibt");
    assert!(base.join("ziel/quelle/sub").is_dir(), "der Ordner war schon vorher da");
    assert!(!base.join("ziel/quelle/sub/tief").exists());

    // Liegt am alten Ort inzwischen etwas Gleichnamiges, wird nichts überschrieben.
    let (_, records) = run_recorded(Request::Transfer { sources: vec![source(&base.join("quelle"), "a.txt")], dest: dest.clone(), mv: true }, None);
    fs::write(base.join("quelle/a.txt"), "neu angelegt").unwrap();
    let errors = run(Request::Undo(records), None);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(fs::read_to_string(base.join("quelle/a.txt")).unwrap(), "neu angelegt");
    assert!(base.join("ziel/a.txt").is_file());
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn deleting_to_the_recycle_bin_can_be_undone() {
    use crate::ops::Undo;
    let base = temp_dir("undo-papierkorb");
    make_tree(&base.join("weg"));
    fs::write(base.join("einzeln.txt"), "einzeln").unwrap();
    let delete = Request::Delete { sources: vec![source(&base, "weg"), source(&base, "einzeln.txt")], permanent: false };
    let (errors, records) = run_recorded(delete, None);
    assert!(errors.is_empty(), "{errors:?}");
    assert!(matches!(records.as_slice(), [Undo::Trashed { paths, .. }] if paths.len() == 2));
    assert!(!base.join("weg").exists() && !base.join("einzeln.txt").exists());
    let errors = run(Request::Undo(records.clone()), None);
    assert!(errors.is_empty(), "{errors:?}");
    assert!(base.join("weg/sub/tief/c.txt").is_file());
    assert_eq!(fs::read_to_string(base.join("einzeln.txt")).unwrap(), "einzeln");
    // Ein zweites Mal gibt es nichts mehr zu holen.
    let errors = run(Request::Undo(records), None);
    assert_eq!(errors.len(), 2, "{errors:?}");
    // Endgültiges Löschen hinterlässt nichts zum Zurücknehmen.
    let (_, records) = run_recorded(Request::Delete { sources: vec![source(&base, "einzeln.txt")], permanent: true }, None);
    assert!(records.is_empty());
    purge_from_bin(&base);
    let _ = fs::remove_dir_all(&base);
}

/// Wartet auf das Ende eines Auftrags, nimmt ihn aus der Liste und liefert seine Fehler.
fn wait_finished(jobs: &mut Jobs, id: u64) -> Vec<String> {
    let start = Instant::now();
    let mut asked: Option<Instant> = None;
    loop {
        if jobs.get(id).expect("Auftrag fehlt").shared.finished.load(Relaxed) {
            return jobs.remove(id).unwrap().shared.errors.lock().unwrap().clone();
        }
        // Eine gerade beantwortete Rückfrage verschwindet erst einen Augenblick später; bleibt sie stehen, ist es eine neue.
        if jobs.pending_conflict().is_none() {
            asked = None;
        } else if asked.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(2) {
            panic!("unerwartete Rückfrage");
        }
        assert!(start.elapsed() < Duration::from_secs(60), "Aufgabe hängt");
        std::thread::sleep(Duration::from_millis(3));
    }
}

/// Wartet, bis ein Auftrag mit einer Rückfrage stehen bleibt: dann läuft er sicher noch.
fn wait_for_question(jobs: &Jobs) {
    let start = Instant::now();
    while jobs.pending_conflict().is_none() {
        assert!(start.elapsed() < Duration::from_secs(30), "keine Rückfrage");
        std::thread::sleep(Duration::from_millis(3));
    }
}

#[test]
fn transfers_on_the_same_drive_wait_their_turn() {
    let base = temp_dir("schlange");
    for name in ["eins", "zwei", "drei", "vier", "fuenf"] {
        make_tree(&base.join(name));
    }
    fs::create_dir_all(base.join("ziel/eins")).unwrap();
    fs::create_dir_all(base.join("anderswo")).unwrap();
    fs::write(base.join("ziel/eins/a.txt"), "schon da").unwrap();
    fs::write(base.join("brief.txt"), "brief").unwrap();
    let dest = Location::Local(base.join("ziel"));
    let (bus, _rx) = test_bus();
    let mut jobs = Jobs::default();
    let copy = |name: &str| Request::Transfer { sources: vec![source(&base, name)], dest: dest.clone(), mv: false };

    // Der erste Auftrag bleibt an einer Rückfrage stehen; die nächsten müssen warten.
    let first = jobs.start(copy("eins"), &bus);
    wait_for_question(&jobs);
    let second = jobs.start(copy("zwei"), &bus);
    let third = jobs.start(copy("drei"), &bus);
    let fourth = jobs.start(copy("vier"), &bus);
    assert!(!jobs.get(first).unwrap().waiting);
    assert!([second, third, fourth].iter().all(|id| jobs.get(*id).unwrap().waiting));

    // Verschieben auf demselben Laufwerk ist nur ein Umhängen und wartet nicht.
    let hop = Request::Transfer { sources: vec![source(&base, "brief.txt")], dest: Location::Local(base.join("anderswo")), mv: true };
    let hop = jobs.start(hop, &bus);
    assert!(!jobs.get(hop).unwrap().waiting);
    let start = Instant::now();
    while !jobs.get(hop).unwrap().shared.finished.load(Relaxed) {
        assert!(start.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(3));
    }
    jobs.remove(hop);
    assert!(base.join("anderswo/brief.txt").is_file());

    // Der erste geht weiter; danach kommen die anderen der Reihe nach an die Reihe.
    jobs.get(first).unwrap().shared.respond(Answer::OverwriteAll);
    assert!(wait_finished(&mut jobs, first).is_empty());
    jobs.pump(&bus);
    assert!(!jobs.get(second).unwrap().waiting && jobs.get(third).unwrap().waiting);
    assert!(wait_finished(&mut jobs, second).is_empty());
    jobs.pump(&bus);
    assert!(wait_finished(&mut jobs, third).is_empty());
    jobs.pump(&bus);
    assert!(wait_finished(&mut jobs, fourth).is_empty());
    for name in ["eins", "zwei", "drei", "vier"] {
        assert_same_tree(&base.join(name), &base.join("ziel").join(name));
    }

    // Ohne Warteschlange startet alles sofort.
    jobs.serial = false;
    fs::write(base.join("ziel/zwei/a.txt"), "x").unwrap();
    let blocker = jobs.start(copy("zwei"), &bus);
    wait_for_question(&jobs);
    let parallel = jobs.start(copy("fuenf"), &bus);
    assert!(!jobs.get(parallel).unwrap().waiting);
    assert!(wait_finished(&mut jobs, parallel).is_empty());
    jobs.get(blocker).unwrap().shared.respond(Answer::SkipAll);
    wait_finished(&mut jobs, blocker);
    let _ = fs::remove_dir_all(&base);
}

// ------------------------------------------------ Gleicher Name, gleiche Größe, anderer Inhalt

/// Führt eine Übertragung aus, beantwortet jede Frage mit `answer` und liefert, wonach gefragt wurde.
/// `cancel_at`: bei der Frage nach dieser Datei wird abgebrochen.
fn run_asked(mv: bool, names: &[&str], base: &Path, answer: Answer, cancel_at: Option<&str>) -> Vec<String> {
    let (bus, _rx) = test_bus();
    let mut jobs = Jobs::default();
    let sources = names.iter().map(|name| source(&base.join("von"), name)).collect();
    let id = jobs.start(Request::Transfer { sources, dest: Location::Local(base.join("nach")), mv }, &bus);
    let (start, mut asked) = (Instant::now(), Vec::new());
    loop {
        let shared = &jobs.get(id).unwrap().shared;
        if shared.finished.load(Relaxed) {
            assert_eq!(*shared.errors.lock().unwrap(), Vec::<String>::new());
            return asked;
        }
        if let Some((_, conflict)) = jobs.pending_conflict() {
            // Bis die Antwort ankommt, steht dieselbe Frage noch einen Augenblick da.
            if asked.last() != Some(&conflict.name) {
                shared.respond(if cancel_at == Some(conflict.name.as_str()) { Answer::Cancel } else { answer });
                asked.push(conflict.name);
            }
        }
        assert!(start.elapsed() < Duration::from_secs(60), "Aufgabe hängt");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// `von` und `nach` mit gleichnamigen Dateien: `gleich.txt` ist auf beiden Seiten gleich groß, `lang.txt` nicht.
fn same_names(name: &str) -> PathBuf {
    let base = temp_dir(name);
    for (file, text) in [("von/gleich.txt", "neu"), ("nach/gleich.txt", "alt"), ("von/lang.txt", "neu und lang"), ("nach/lang.txt", "alt"), ("von/frei.txt", "frei")] {
        fs::create_dir_all(base.join(file).parent().unwrap()).unwrap();
        fs::write(base.join(file), text).unwrap();
    }
    base
}

#[test]
fn a_file_of_the_same_size_is_not_taken_for_a_copy() {
    let read = |base: &Path, file: &str| fs::read_to_string(base.join(file)).ok();
    for mv in [false, true] {
        let base = same_names(&format!("gleich-gross-{mv}"));
        let asked = run_asked(mv, &["frei.txt", "gleich.txt", "lang.txt"], &base, Answer::Skip, None);
        assert_eq!(asked, ["gleich.txt", "lang.txt"]);
        // Übersprungenes bleibt auf beiden Seiten, wie es war, auch beim Verschieben.
        for (file, text) in [("von/gleich.txt", "neu"), ("nach/gleich.txt", "alt"), ("von/lang.txt", "neu und lang"), ("nach/lang.txt", "alt"), ("nach/frei.txt", "frei")] {
            assert_eq!(read(&base, file).as_deref(), Some(text), "{file}, mv = {mv}");
        }
        assert_eq!(base.join("von/frei.txt").exists(), !mv);
        let _ = fs::remove_dir_all(&base);
    }
}

#[test]
fn a_canceled_transfer_asks_again_when_it_is_repeated() {
    for mv in [false, true] {
        let base = same_names(&format!("noch-einmal-{mv}"));
        let names = ["frei.txt", "gleich.txt", "lang.txt"];
        assert_eq!(run_asked(mv, &names, &base, Answer::Skip, Some("gleich.txt")), ["gleich.txt"]);
        // Dieselbe Auswahl noch einmal: Was vom ersten Lauf im Ziel liegt, gilt nicht stillschweigend als erledigt.
        let again: &[&str] = if mv { &names[1..] } else { &names };
        let asked = run_asked(mv, again, &base, Answer::Skip, None);
        assert_eq!(asked, again);
        for (file, text) in [("von/gleich.txt", "neu"), ("nach/gleich.txt", "alt"), ("von/lang.txt", "neu und lang"), ("nach/lang.txt", "alt"), ("nach/frei.txt", "frei")] {
            assert_eq!(fs::read_to_string(base.join(file)).unwrap(), text, "{file}, mv = {mv}");
        }
        let _ = fs::remove_dir_all(&base);
    }
}

// ------------------------------------------------ Verknüpfte Ordner und leere Ordner

/// Legt eine Verknüpfung auf einen Ordner an (Junction, das geht ohne Administratorrechte).
fn make_link(link: &Path, target: &Path) {
    // mklink hält Schrägstriche für Schalter.
    let plain = |path: &Path| path.to_string_lossy().replace('/', "\\");
    let done = std::process::Command::new("cmd").args(["/C", "mklink", "/J", &plain(link), &plain(target)]).output().unwrap();
    assert!(done.status.success() && is_link(link), "{done:?}");
}

fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

fn shift(sources: Vec<Source>, dest: PathBuf) -> Request {
    Request::Transfer { sources, dest: Location::Local(dest), mv: true }
}

/// Von einem verknüpften Ordner geht nur die Verknüpfung, nicht der Inhalt dahinter.
#[test]
fn links_leave_their_target_alone() {
    let base = temp_dir("verknuepft");
    make_tree(&base.join("echt"));
    make_link(&base.join("echt/sub/weiter"), &base.join("echt/leer"));
    make_link(&base.join("verweis"), &base.join("echt"));
    // Im Ziel gibt es den Ordner schon: es geht Datei für Datei, wie auf ein anderes Laufwerk.
    fs::create_dir_all(base.join("ziel/verweis")).unwrap();
    let errors = run(shift(vec![source(&base, "verweis")], base.join("ziel")), None);
    assert_eq!(errors, Vec::<String>::new());
    assert!(!is_link(&base.join("verweis")) && is_link(&base.join("echt/sub/weiter")));
    fs::remove_dir(base.join("echt/sub/weiter")).unwrap();
    fs::remove_dir(base.join("ziel/verweis/sub/weiter")).unwrap();
    assert_same_tree(&base.join("echt"), &base.join("ziel/verweis"));
    assert!(base.join("echt/a.txt").is_file() && base.join("echt/leer").is_dir());

    make_link(&base.join("verweis"), &base.join("echt"));
    let errors = run(Request::Delete { sources: vec![source(&base, "verweis")], permanent: true }, None);
    assert_eq!(errors, Vec::<String>::new());
    assert!(base.join("echt/sub/tief/c.txt").is_file() && !is_link(&base.join("verweis")));
    let _ = fs::remove_dir_all(&base);
}

/// Verknüpfungen in einem Ordner, der Datei für Datei umzieht: ihnen wird nicht gefolgt, also bleiben sie stehen.
#[test]
fn links_inside_a_moved_folder_stay_where_they_are() {
    let base = temp_dir("verknuepft-innen");
    make_tree(&base.join("bilder"));
    make_tree(&base.join("projekt"));
    make_link(&base.join("projekt/sub/tief/bilder"), &base.join("bilder"));
    fs::create_dir_all(base.join("ziel/projekt")).unwrap();
    let errors = run(shift(vec![source(&base, "projekt")], base.join("ziel")), None);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("projekt/sub/tief/bilder"), "{errors:?}");
    assert!(is_link(&base.join("projekt/sub/tief/bilder")) && base.join("bilder/a.txt").is_file());
    assert!(!base.join("ziel/projekt/sub/tief/bilder").exists());
    // Alles andere ist umgezogen, samt den Ordnern, die dabei leer wurden.
    assert!(base.join("ziel/projekt/sub/tief/c.txt").is_file() && base.join("ziel/projekt/leer").is_dir());
    assert!(!base.join("projekt/a.txt").exists() && !base.join("projekt/leer").exists());
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn a_link_that_leads_nowhere_is_not_removed_by_a_move() {
    let base = temp_dir("verknuepft-weg");
    make_tree(&base.join("echt"));
    make_link(&base.join("verweis"), &base.join("echt"));
    let from = source(&base, "verweis");
    fs::create_dir_all(base.join("ziel/verweis")).unwrap();
    fs::rename(base.join("echt"), base.join("abgezogen")).unwrap();
    let errors = run(shift(vec![from], base.join("ziel")), None);
    assert!(errors.len() == 1 && is_link(&base.join("verweis")), "{errors:?}");
    let _ = fs::remove_dir_all(&base);
}

/// Eine Verknüpfung zusammen mit dem Ordner, auf den sie zeigt: beide kommen vollständig an.
#[test]
fn a_link_can_be_moved_together_with_its_target() {
    for names in [["echt", "verweis"], ["verweis", "echt"]] {
        let base = temp_dir("verknuepft-beide");
        make_tree(&base.join("vorlage"));
        make_tree(&base.join("echt"));
        make_link(&base.join("verweis"), &base.join("echt"));
        for name in names {
            fs::create_dir_all(base.join("ziel").join(name)).unwrap();
        }
        let errors = run(shift(names.map(|name| source(&base, name)).to_vec(), base.join("ziel")), None);
        assert_eq!(errors, Vec::<String>::new());
        for name in names {
            assert_same_tree(&base.join("vorlage"), &base.join("ziel").join(name));
            assert!(fs::symlink_metadata(base.join(name)).is_err(), "{name}");
        }
        let _ = fs::remove_dir_all(&base);
    }
}

/// Blieb die Verknüpfung stehen, liegt der Inhalt an beiden Orten. Das Zurücknehmen entfernt dann die Kopien und
/// rührt das Original nicht an.
#[test]
fn undoing_half_a_move_of_a_link_removes_only_the_copies() {
    for answer in [Answer::Cancel, Answer::Skip] {
        let base = temp_dir("verknuepft-halb");
        make_tree(&base.join("echt"));
        make_link(&base.join("verweis"), &base.join("echt"));
        fs::create_dir_all(base.join("ziel/verweis/sub/tief")).unwrap();
        fs::write(base.join("ziel/verweis/sub/tief/c.txt"), "schon da").unwrap();
        let (errors, records) = run_recorded(shift(vec![source(&base, "verweis")], base.join("ziel")), Some(answer));
        assert_eq!(errors, Vec::<String>::new());
        assert!(is_link(&base.join("verweis")) && base.join("ziel/verweis/a.txt").is_file());
        let errors = run(Request::Undo(records), None);
        purge_from_bin(&base);
        assert_eq!(errors, Vec::<String>::new());
        assert_eq!(fs::read_to_string(base.join("ziel/verweis/sub/tief/c.txt")).unwrap(), "schon da");
        for name in ["a.txt", "groß.bin", "sub/b.txt", "sub/tief/c.txt"] {
            assert!(base.join("echt").join(name).is_file(), "{name}");
            assert!(name.ends_with("c.txt") || !base.join("ziel/verweis").join(name).exists(), "{name}");
        }
        let _ = fs::remove_dir_all(&base);
    }
}

/// Eine ganz umgezogene Verknüpfung kommt beim Zurücknehmen als Ordner wieder. Der echte Ordner bleibt, wie er ist.
#[test]
fn undoing_a_move_of_a_link_keeps_the_target() {
    let base = temp_dir("verknuepft-heim");
    make_tree(&base.join("vorlage"));
    make_tree(&base.join("echt"));
    make_link(&base.join("verweis"), &base.join("echt"));
    fs::create_dir_all(base.join("ziel/verweis")).unwrap();
    let (errors, records) = run_recorded(shift(vec![source(&base, "verweis")], base.join("ziel")), None);
    assert_eq!(errors, Vec::<String>::new());
    assert_eq!(run(Request::Undo(records), None), Vec::<String>::new());
    assert_same_tree(&base.join("vorlage"), &base.join("echt"));
    assert_same_tree(&base.join("vorlage"), &base.join("verweis"));
    assert_eq!(fs::read_dir(base.join("ziel/verweis")).unwrap().count(), 0);
    let _ = fs::remove_dir_all(&base);
}

/// Leere Ordner kommen beim Zurücknehmen mit zurück, auch wenn sonst nichts umgezogen ist.
#[test]
fn undoing_a_move_brings_empty_folders_back() {
    let base = temp_dir("leer-heim");
    make_tree(&base.join("vorlage"));
    make_tree(&base.join("voll"));
    fs::create_dir_all(base.join("hohl/innen/ganz innen")).unwrap();
    for name in ["voll", "hohl"] {
        fs::create_dir_all(base.join("ziel").join(name)).unwrap();
        let (errors, records) = run_recorded(shift(vec![source(&base, name)], base.join("ziel")), None);
        assert_eq!(errors, Vec::<String>::new());
        assert!(!base.join(name).exists());
        // Vier Dateien, sonst der eine innerste Ordner
        assert_eq!(records.iter().map(Undo::count).sum::<usize>(), if name == "voll" { 4 } else { 1 });
        assert_eq!(run(Request::Undo(records), None), Vec::<String>::new());
        assert_eq!(fs::read_dir(base.join("ziel").join(name)).unwrap().count(), 0, "in ziel/{name} blieb etwas liegen");
    }
    assert_same_tree(&base.join("vorlage"), &base.join("voll"));
    assert!(base.join("hohl/innen/ganz innen").is_dir());
    let _ = fs::remove_dir_all(&base);
}

/// Dasselbe zwischen zwei echten Laufwerken: `TC_OTHER=<leerer Ordner auf einem anderen Laufwerk als %TEMP%>`
#[test]
#[ignore = "braucht ein zweites Laufwerk (TC_OTHER)"]
fn moving_links_and_empty_folders_to_another_drive() {
    let far = PathBuf::from(std::env::var("TC_OTHER").unwrap());
    let base = temp_dir("anderes-laufwerk");
    assert!(fs::rename(base.join("."), far.join("probe")).is_err(), "TC_OTHER liegt auf demselben Laufwerk");
    make_tree(&base.join("vorlage"));
    make_tree(&base.join("echt"));
    make_tree(&base.join("ordner"));
    make_link(&base.join("verweis"), &base.join("echt"));
    make_link(&base.join("ordner/innen"), &base.join("echt"));
    let sources = ["verweis", "ordner"].map(|name| source(&base, name)).to_vec();
    let (errors, records) = run_recorded(shift(sources, far.clone()), None);
    assert!(errors.len() == 1 && errors[0].contains("ordner/innen"), "{errors:?}");
    assert_same_tree(&base.join("vorlage"), &base.join("echt"));
    assert_same_tree(&base.join("vorlage"), &far.join("verweis"));
    assert_same_tree(&base.join("vorlage"), &far.join("ordner"));
    assert!(!is_link(&base.join("verweis")) && is_link(&base.join("ordner/innen")));

    assert_eq!(run(Request::Undo(records), None), Vec::<String>::new());
    fs::remove_dir(base.join("ordner/innen")).unwrap();
    for name in ["echt", "verweis", "ordner"] {
        assert_same_tree(&base.join("vorlage"), &base.join(name));
    }
    assert_eq!(fs::read_dir(&far).unwrap().count(), 0, "auf dem anderen Laufwerk blieb etwas liegen");
    let _ = fs::remove_dir_all(&base);
}

// ------------------------------------------------ Derselbe Ordner in anderer Schreibweise

/// Wege zu `dir`, die Windows für denselben Ordner hält: in Großbuchstaben, über eine Verknüpfung neben ihm und, wo
/// das geht, über die Netzwerkfreigabe dieses PCs.
fn other_ways(dir: &Path) -> Vec<PathBuf> {
    let plain = dir.to_string_lossy().into_owned();
    let link = dir.with_extension("verweis");
    make_link(&link, dir);
    let share = PathBuf::from(format!("\\\\localhost\\{}", plain.replacen(':', "$", 1)));
    [PathBuf::from(plain.to_uppercase()), link, share].into_iter().filter(|way| way.is_dir()).collect()
}

/// Verschieben in den Ordner, in dem alles schon liegt: es bleibt, wie es ist, samt leeren Ordnern.
#[test]
fn moving_into_the_same_folder_changes_nothing() {
    let base = temp_dir("gleich");
    let root = base.join("daten");
    make_tree(&base.join("vorlage"));
    make_tree(&root);
    fs::create_dir_all(root.join("hohl/innen")).unwrap();
    make_link(&root.join("verweis"), &root.join("hohl"));
    for way in other_ways(&root) {
        let sources = ["leer", "hohl", "verweis", "sub", "a.txt"].map(|name| source(&root, name)).to_vec();
        let (errors, records) = run_recorded(shift(sources, way.clone()), None);
        assert!(errors.len() == 1 && records.is_empty(), "{way:?}: {errors:?}");
        assert_same_tree(&base.join("vorlage"), &root);
        assert!(root.join("hohl/innen").is_dir() && root.join("verweis/innen").is_dir(), "{way:?}");
    }
    let _ = fs::remove_dir_all(&base);
}

/// Kopieren in denselben Ordner legt wie sonst Doppel daneben, statt nach dem Überschreiben mit sich selbst zu fragen.
#[test]
fn copying_into_the_same_folder_adds_duplicates() {
    let base = temp_dir("gleich-kopie");
    let root = base.join("daten");
    make_tree(&root);
    for (nr, way) in other_ways(&root).into_iter().enumerate() {
        let sources = ["a.txt", "sub"].map(|name| source(&root, name)).to_vec();
        let errors = run(Request::Transfer { sources, dest: Location::Local(way), mv: false }, None);
        assert_eq!(errors, Vec::<String>::new());
        let nr = nr + 2;
        assert!(root.join(format!("a ({nr}).txt")).is_file() && root.join(format!("sub ({nr})/tief/c.txt")).is_file());
    }
    let _ = fs::remove_dir_all(&base);
}

/// Ein Ordner passt nicht in sich selbst, auch wenn das Ziel anders geschrieben ist oder noch gar nicht besteht.
#[test]
fn a_folder_is_not_moved_into_itself() {
    let base = temp_dir("in-sich");
    let root = base.join("daten");
    make_tree(&base.join("vorlage"));
    make_tree(&root);
    for way in other_ways(&root) {
        for inside in ["leer", "sub/tief", "neu/noch neuer"] {
            for mv in [true, false] {
                let request = Request::Transfer { sources: vec![source(&base, "daten")], dest: Location::Local(way.join(inside)), mv };
                let errors = run(request, None);
                assert!(errors.len() == 1 && errors[0].contains("daten"), "{way:?} {inside}: {errors:?}");
                assert_same_tree(&base.join("vorlage"), &root);
                assert!(!root.join("neu").exists() && fs::read_dir(root.join("leer")).unwrap().count() == 0);
            }
        }
    }
    // Eine Verknüpfung darf dagegen in den Ordner, auf den sie zeigt.
    let link = root.with_extension("verweis");
    let errors = run(shift(vec![source(&base, "daten.verweis")], root.join("sub")), None);
    assert_eq!(errors, Vec::<String>::new());
    assert!(is_link(&root.join("sub/daten.verweis")) && !is_link(&link));
    let _ = fs::remove_dir_all(&base);
}

/// Führt der Name im Ziel über eine Verknüpfung zurück zur Quelle, gibt es dort nichts zu verschieben.
#[test]
fn a_folder_that_the_destination_links_to_stays() {
    let base = temp_dir("rueckweg");
    make_tree(&base.join("vorlage"));
    make_tree(&base.join("ganz"));
    make_tree(&base.join("teils"));
    fs::create_dir_all(base.join("teils/sub/hohl")).unwrap();
    fs::create_dir_all(base.join("ziel/teils")).unwrap();
    make_link(&base.join("ziel/ganz"), &base.join("ganz"));
    make_link(&base.join("ziel/teils/sub"), &base.join("teils/sub"));
    let (errors, records) = run_recorded(shift(vec![source(&base, "ganz"), source(&base, "teils")], base.join("ziel")), None);
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(errors[0].starts_with("ganz: ") && errors[1].starts_with("teils/sub: "), "{errors:?}");
    assert_same_tree(&base.join("vorlage"), &base.join("ganz"));
    assert!(base.join("teils/sub/hohl").is_dir() && base.join("teils/sub/tief/c.txt").is_file());
    // Der Rest von „teils" ist umgezogen und kommt auch wieder zurück.
    assert!(!base.join("teils/a.txt").exists() && !base.join("teils/leer").exists());
    assert_same_tree(&base.join("vorlage"), &base.join("ziel/teils"));
    assert_eq!(run(Request::Undo(records), None), Vec::<String>::new());
    assert_same_tree(&base.join("vorlage"), &base.join("teils"));
    assert!(is_link(&base.join("ziel/teils/sub")) && !base.join("ziel/teils/leer").exists());
    let _ = fs::remove_dir_all(&base);
}

/// Zieht aus „Fotos" ein weiteres „Fotos" eine Ebene höher, ist der Ordner im Ziel zugleich eine der Quellen. Leere
/// Ordner darin gehen dabei nicht verloren, und das Zurücknehmen stellt alles wieder her.
#[test]
fn moving_up_into_a_folder_of_the_same_name_keeps_empty_folders() {
    let base = temp_dir("ebene");
    let fotos = base.join("Fotos");
    // Der mittlere von drei gleichnamigen Ordnern
    fs::create_dir_all(fotos.join("Fotos/Fotos")).unwrap();
    let (errors, records) = run_recorded(shift(vec![source(&fotos, "Fotos")], base.clone()), None);
    assert_eq!(errors, Vec::<String>::new());
    assert!(fotos.join("Fotos").is_dir() && !fotos.join("Fotos/Fotos").exists());
    assert_eq!(run(Request::Undo(records), None), Vec::<String>::new());
    assert!(fotos.join("Fotos/Fotos").is_dir());
    fs::remove_dir_all(&fotos).unwrap();

    // Zwei Ordner, von denen der eine an die Stelle des anderen rückt
    fs::create_dir_all(base.join("alt")).unwrap();
    fs::create_dir_all(fotos.join("alt")).unwrap();
    fs::create_dir_all(fotos.join("Fotos/alt")).unwrap();
    fs::write(base.join("alt/1.txt"), "eins").unwrap();
    fs::write(fotos.join("alt/2.txt"), "zwei").unwrap();
    let sources = vec![source(&fotos, "Fotos"), source(&fotos, "alt")];
    let (errors, records) = run_recorded(shift(sources, base.clone()), None);
    assert_eq!(errors, Vec::<String>::new());
    assert!(fotos.join("alt").is_dir() && !fotos.join("Fotos").exists());
    assert!(base.join("alt/1.txt").is_file() && base.join("alt/2.txt").is_file());
    assert_eq!(run(Request::Undo(records), None), Vec::<String>::new());
    assert!(fotos.join("Fotos/alt").is_dir() && fotos.join("alt/2.txt").is_file() && base.join("alt/1.txt").is_file());

    // Dasselbe über eine Verknüpfung im Ziel
    fs::create_dir_all(base.join("q/b/c/leer")).unwrap();
    fs::create_dir_all(base.join("z/b/c")).unwrap();
    make_link(&base.join("z/b/c/leer"), &base.join("q/b/c"));
    let errors = run(shift(vec![source(&base.join("q"), "b")], base.join("z")), None);
    assert!(errors.is_empty() && base.join("z/b/c").is_dir(), "{errors:?}");
    let _ = fs::remove_dir_all(&base);
}

// ------------------------------------------------ Überschreiben beim Entpacken

/// Ein ZIP mit diesen Dateien, ungepackt, damit ihr Inhalt darin wiederzufinden ist
fn make_zip(path: &Path, files: &[(&str, &[u8])]) {
    use std::io::Write;
    let mut writer = zip::ZipWriter::new(fs::File::create(path).unwrap());
    let time = zip::DateTime::from_date_and_time(2020, 2, 3, 4, 5, 6).unwrap();
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored).last_modified_time(time);
    for (name, content) in files {
        writer.start_file(*name, options).unwrap();
        writer.write_all(content).unwrap();
    }
    writer.finish().unwrap();
}

/// Alles, was im Archiv obenauf liegt, nach `dest`
fn unpack(archive: &Path, dest: &Path) -> Request {
    let dir = Location::Zip { archive: archive.to_path_buf(), inner: String::new() };
    let entries = crate::archive::list(archive, "").unwrap().entries;
    let sources = entries.iter().map(|e| Source { dir: dir.clone(), name: e.name.clone(), is_dir: e.is_dir, size: e.size }).collect();
    Request::Transfer { sources, dest: Location::Local(dest.to_path_buf()), mv: false }
}

/// Die Namen in einem Ordner
fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

/// Das Archiv enthält eine Datei mit seinem eigenen Namen und wird dort entpackt, wo es liegt.
#[test]
fn an_archive_survives_a_file_of_its_own_name() {
    let base = temp_dir("zip-selbst");
    let dir = base.join("Ordner");
    fs::create_dir_all(dir.join("unter")).unwrap();
    let mut ways = other_ways(&dir);
    ways.push(dir.clone());
    for way in ways {
        for (inner, inside) in [("Daten.zip", "Daten.zip"), ("unter/daten.zip", "unter\\Daten.zip")] {
            let archive = dir.join(inside);
            make_zip(&archive, &[("z.txt", b"z"), (inner, b"innen"), ("a.txt", b"a")]);
            let before = fs::read(&archive).unwrap();
            let (errors, records) = run_recorded(unpack(&archive, &way), Some(Answer::Overwrite));
            assert!(errors.is_empty(), "{way:?} {inner}: {errors:?}");
            assert!(fs::read(&archive).unwrap() == before, "{way:?} {inner}: das Archiv ist nicht mehr dasselbe");
            let copy = dir.join(inner.replace(".zip", " (2).zip"));
            assert_eq!(fs::read(&copy).unwrap(), b"innen");
            assert_eq!((fs::read(dir.join("a.txt")).unwrap(), fs::read(dir.join("z.txt")).unwrap()), (b"a".to_vec(), b"z".to_vec()));
            // Zurückgenommen wird nur, was dazukam.
            assert_eq!(run(Request::Undo(records), None), Vec::<String>::new());
            assert!(!copy.exists() && !dir.join("a.txt").exists() && fs::read(&archive).unwrap() == before);
            fs::remove_file(&archive).unwrap();
        }
    }
    let _ = fs::remove_dir_all(&base);
}

/// Kleine Dateien werden im Speicher gesammelt, große neben der alten. Diese Größen treffen beides.
const SMALL_AND_LARGE: [usize; 2] = [700_000, 9_000_000];

/// Lässt sich eine Datei nicht ganz entpacken, bleibt die vorhandene, wie sie war.
#[test]
fn a_damaged_archive_does_not_cost_the_existing_file() {
    for size in SMALL_AND_LARGE {
        let base = temp_dir("zip-kaputt");
        let (archive, dest) = (base.join("Daten.zip"), base.join("ziel"));
        fs::create_dir_all(&dest).unwrap();
        let content = vec![b'n'; size];
        make_zip(&archive, &[("gross.bin", &content), ("neu.bin", &content), ("heil.txt", b"heil")]);
        // Je ein Byte in den beiden großen Dateien ändern: die Prüfsumme stimmt dann nicht mehr.
        let mut bytes = fs::read(&archive).unwrap();
        bytes[size - 1000] = b'x';
        bytes[2 * size - 1000] = b'x';
        fs::write(&archive, bytes).unwrap();
        fs::write(dest.join("gross.bin"), "die gute Fassung").unwrap();
        fs::write(dest.join("heil.txt"), "alt").unwrap();
        let errors = run(unpack(&archive, &dest), Some(Answer::Overwrite));
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert_eq!(fs::read_to_string(dest.join("gross.bin")).unwrap_or_default(), "die gute Fassung");
        assert_eq!(fs::read_to_string(dest.join("heil.txt")).unwrap(), "heil");
        assert_eq!(names_in(&dest), ["gross.bin", "heil.txt"]);
        let _ = fs::remove_dir_all(&base);
    }
}

/// Die neue Datei tritt an die Stelle der alten, mit deren Eigenschaften. Geht das nicht, bleibt die alte.
#[test]
fn unpacking_over_a_file_replaces_it_as_a_whole() {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    for size in SMALL_AND_LARGE {
        let base = temp_dir("zip-ersetzen");
        // Einmal ist der Pfad länger, als Windows es ohne Weiteres zulässt.
        let long = if size == SMALL_AND_LARGE[0] { 4 } else { 120 };
        let (archive, dest) = (base.join("Daten.zip"), base.join("o".repeat(long)).join("p".repeat(long)));
        fs::create_dir_all(&dest).unwrap();
        // Eine Datei und ein Ordner mit Namen, die sonst die Zwischendatei bekäme, gehören jemand anderem.
        let (target, foreign) = (dest.join("a.txt"), dest.join("a.txt.teil"));
        fs::write(&foreign, "fremd").unwrap();
        fs::create_dir(dest.join("a.txt.2.teil")).unwrap();
        let new = vec![b'n'; size];
        make_zip(&archive, &[("a.txt", &new)]);
        let overwrite = || run(unpack(&archive, &dest), Some(Answer::Overwrite));
        // Die alte Datei ist einmal kürzer, einmal länger als die neue.
        for old in ["alt".to_owned(), "alt".repeat(size / 2)] {
            let state = |path: &Path| match fs::read(path).unwrap() {
                bytes if bytes == new => "neu",
                bytes if bytes == old.as_bytes() => "alt",
                _ => "etwas anderes",
            };
            use std::io::Write;
            let _ = fs::remove_file(&target);
            let mut hidden = fs::OpenOptions::new().write(true).create_new(true).attributes(2).open(&target).unwrap();
            hidden.write_all(old.as_bytes()).unwrap();
            drop(hidden);
            let created = fs::metadata(&target).unwrap().creation_time();
            assert_eq!((overwrite(), state(&target)), (vec![], "neu"));
            let meta = fs::metadata(&target).unwrap();
            assert!(meta.file_attributes() & 2 != 0 && meta.creation_time() == created, "Eigenschaften gingen verloren");
            let local = chrono::DateTime::<chrono::Local>::from(meta.modified().unwrap());
            assert_eq!(local.format("%Y-%m-%d %H:%M:%S").to_string(), "2020-02-03 04:05:06");

            let protect = |on: bool| {
                let mut rights = fs::metadata(&target).unwrap().permissions();
                rights.set_readonly(on);
                fs::set_permissions(&target, rights).unwrap();
            };
            fs::write(&target, &old).unwrap();
            protect(true);
            assert_eq!((overwrite().len(), state(&target)), (1, "alt"));
            protect(false);

            // In einem anderen Programm offen, das dabei mehr oder weniger erlaubt: 1 lesen, 2 schreiben, 4 löschen
            for (share, allowed) in [(7, true), (3, size == SMALL_AND_LARGE[0]), (1, false), (0, false)] {
                fs::write(&target, &old).unwrap();
                let held = fs::OpenOptions::new().read(true).share_mode(share).open(&target).unwrap();
                let errors = overwrite();
                drop(held);
                assert_eq!((errors.is_empty(), state(&target)), (allowed, if allowed { "neu" } else { "alt" }), "Freigabe {share}: {errors:?}");
            }
            assert_eq!(names_in(&dest), ["a.txt", "a.txt.2.teil", "a.txt.teil"]);
            assert_eq!(fs::read_to_string(&foreign).unwrap(), "fremd");

            // Über einen Verweis auf eine Datei hinweg; den anzulegen erlaubt Windows nicht jedem.
            let real = base.join("echt.txt");
            fs::write(&real, &old).unwrap();
            fs::remove_file(&target).unwrap();
            if std::os::windows::fs::symlink_file(&real, &target).is_ok() {
                assert_eq!((overwrite(), state(&real)), (vec![], "neu"));
                assert!(fs::symlink_metadata(&target).unwrap().file_type().is_symlink(), "der Verweis ist weg");
                fs::remove_file(&target).unwrap();
            } else {
                println!("ohne Verweis geprüft");
            }
        }
        let _ = fs::remove_dir_all(&base);
    }
}

/// Kein Eintrag gelangt aus dem Zielordner hinaus, auch nicht mit einem vollständigen Pfad.
#[test]
fn a_zip_entry_cannot_leave_the_destination() {
    let base = temp_dir("zip-hinaus");
    let (archive, dest, outside) = (base.join("Daten.zip"), base.join("ziel"), base.join("draussen.txt"));
    fs::create_dir_all(&dest).unwrap();
    let full = outside.to_string_lossy().replace('\\', "/");
    make_zip(&archive, &[(&full, b"boese"), ("../auch.txt", b"boese"), ("10:30.txt", b"Termin"), ("gut.txt", b"gut")]);
    assert_eq!(run(unpack(&archive, &dest), None), Vec::<String>::new());
    assert_eq!(names_in(&base), ["Daten.zip", "ziel"]);
    // Auch nicht mit Schreibweisen, die Windows von sich aus zurechtrückt. Ob sie dabei entpackt werden, ist gleich.
    let tricks = base.join("Tricks.zip");
    let names = [".. /a.txt", "../ b.txt", "..\\c.txt", ".../d.txt", "x/.. /.. /e.txt", "//localhost/C$/f.txt", "\\\\?\\C:\\g.txt", ". ./h.txt", "x/../../i.txt"];
    make_zip(&tricks, &names.map(|name| (name, &b"boese"[..])));
    let _ = run(unpack(&tricks, &base.join("tricks")), Some(Answer::Overwrite));
    assert_eq!(names_in(&base), ["Daten.zip", "Tricks.zip", "tricks", "ziel"]);
    let _ = fs::remove_dir_all(base.join("tricks"));
    // Was einen Doppelpunkt im Namen hat, geht trotzdem nicht verloren.
    assert_eq!(fs::read(dest.join(full.replace(':', "_"))).unwrap(), b"boese");
    assert_eq!((fs::read(dest.join("10_30.txt")).unwrap(), fs::read(dest.join("gut.txt")).unwrap()), (b"Termin".to_vec(), b"gut".to_vec()));
    assert_eq!(names_in(&dest).len(), 3);
    let _ = fs::remove_dir_all(&base);
}

/// Zwei Dateien, die sich nur im Doppelpunkt unterscheiden, kommen beide an.
#[test]
fn files_that_differ_only_in_a_colon_are_both_unpacked() {
    let base = temp_dir("zip-doppelpunkt");
    let (archive, dest) = (base.join("Daten.zip"), base.join("ziel"));
    fs::create_dir_all(&dest).unwrap();
    make_zip(&archive, &[("a/10:30.txt", b"eins"), ("a/10_30.txt", b"zwei"), ("a/10_30 (2).txt", b"drei"), ("A/10::30", b"vier"), ("a/10_:30", b"fuenf")]);
    assert_eq!(run(unpack(&archive, &dest), None), Vec::<String>::new());
    let read = |name: &str| fs::read_to_string(dest.join("a").join(name)).unwrap();
    assert_eq!(names_in(&dest.join("a")), ["10_30 (2).txt", "10_30 (3).txt", "10_30.txt", "10__30", "10__30 (2)"]);
    assert_eq!([read("10_30.txt"), read("10_30 (2).txt"), read("10_30 (3).txt")], ["zwei", "drei", "eins"]);
    assert_eq!([read("10__30"), read("10__30 (2)")], ["vier", "fuenf"]);
    let _ = fs::remove_dir_all(&base);
}

/// Hat ein anderes Programm die alte Datei in den Speicher eingeblendet, lässt Windows sie nicht kürzen. Dann bleibt sie
/// ganz, statt vorn neu und hinten alt zu sein.
#[test]
fn a_file_mapped_by_another_program_is_not_half_overwritten() {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Memory::{CreateFileMappingW, FILE_MAP_READ, MapViewOfFile, PAGE_READONLY, UnmapViewOfFile};
    let base = temp_dir("zip-eingeblendet");
    let (archive, dest) = (base.join("Daten.zip"), base.join("ziel"));
    fs::create_dir_all(&dest).unwrap();
    make_zip(&archive, &[("a.txt", b"neu")]);
    let old = "alt".repeat(100_000);
    fs::write(dest.join("a.txt"), &old).unwrap();
    let file = fs::File::open(dest.join("a.txt")).unwrap();
    unsafe {
        let mapping = CreateFileMappingW(file.as_raw_handle(), std::ptr::null(), PAGE_READONLY, 0, 0, std::ptr::null());
        let view = MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0);
        assert!(!view.Value.is_null());
        assert_eq!(run(unpack(&archive, &dest), Some(Answer::Overwrite)).len(), 1);
        assert!(fs::read_to_string(dest.join("a.txt")).unwrap() == old);
        UnmapViewOfFile(view);
        CloseHandle(mapping);
    }
    drop(file);
    assert_eq!(run(unpack(&archive, &dest), Some(Answer::Overwrite)), Vec::<String>::new());
    assert_eq!(fs::read_to_string(dest.join("a.txt")).unwrap(), "neu");
    let _ = fs::remove_dir_all(&base);
}
