//! End-to-end worksheet import in a disposable native store. No network, AI or
//! authoring environment is needed. Media bytes are generated here for the test.
#![cfg(not(target_arch = "wasm32"))]
use base64::Engine;
use serde_json::{Value, json};
use sha2::Digest;
use std::io::{Cursor, Read};
use vershion::{App, examui, formats, model, store};

const DESCRIPTION: &str = r#"A bar on [3, 7] and a tick. "A" < "B" & δ."#;

const OPTION_DESCRIPTION: &str = r#"A point in (3, 7] on the number line. "B" & δ."#;

fn fixture() -> Value {
    let mut png = Cursor::new(Vec::new());
    image::RgbImage::from_pixel(32, 12, image::Rgb([18, 131, 127]))
        .write_to(&mut png, image::ImageFormat::Png).unwrap();
    let id = format!("sha256:{:x}", sha2::Sha256::digest(png.get_ref()));
    let bytes = base64::engine::general_purpose::STANDARD.encode(png.get_ref());
    let mut pic = json!({"type":"block-image","asset":id,"alt":"PRIVATE_ALT","caption":"CAPTION_ONLY",
        "worksheetStudentAlt":DESCRIPTION,"worksheetAnswerSpaces":2});
    let doc = |text: &str| json!({"type":"document","content":[
        {"type":"paragraph","content":[{"type":"text","text":text}]}]});
    let mut with_image = doc("Picture");
    with_image["content"].as_array_mut().unwrap().push(pic.clone());
    with_image["content"].as_array_mut().unwrap().push(doc("After the graph")["content"][0].clone());
    pic["worksheetAnswerSpaces"] = json!(3);
    pic["worksheetStudentAlt"] = json!(OPTION_DESCRIPTION);
    let qs = json!([
        {"id":"a","type":"short-answer","points":0,"stem":with_image,"suggestedAnswer":doc("KEY_ONLY")},
        {"id":"b","type":"multiple-choice","points":2.75,"stem":doc("Choice"),"choices":[
            {"content":doc("First"),"locked":true,"correct":false},
            {"content":{"type":"document","content":[pic]},"locked":true,"correct":true}]}
    ]);
    let pos = |id: &str, lines: u8, space: &str| json!({
        "question":{"bank":"sheet","question":id}, "workLines":lines, "space":space, "pageBreak":true
    });
    json!({"format":"test-parrot/package","formatVersion":"0.1.0","generator":{"name":"MyOpenSTEM","version":"3"},
        "questionBanks":[{"id":"sheet","record":{"generator":{"name":"MyOpenSTEM","version":"3"},"format":"test-parrot/question-bank","formatVersion":"0.10.0",
            "bank":{"name":"Synthetic","questions":qs},"media":[{"id":id,"mimeType":"image/png","data":bytes}]}}],
        "exams":[{"format":"test-parrot/exam","formatVersion":"0.5.0","name":"Synthetic","positions":[
            pos("b",0,"blank"),pos("a",4,"lines"),pos("b",3,"grid")]}]})
}

fn word(path: &std::path::Path) -> String {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut xml = String::new();
    archive.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();
    roxmltree::Document::parse(&xml).unwrap();
    xml
}

#[test]
fn worksheet_reopens_with_media_and_separate_student_and_key_pages() {
    let root = tempfile::tempdir().unwrap();
    store::init(Box::new(store::FsBackend::new(root.path())));
    let mut app = App::new_from(&egui::Context::default());
    let mut file = fixture();
    // Even a damaged *last* picture must fail before the earlier valid
    // picture is published. No partial bank or exam should be staged.
    let mut broken = file.clone();
    let bad_id = format!("sha256:{}", "0".repeat(64));
    let record = &mut broken["questionBanks"][0]["record"];
    record["bank"]["questions"][1]["choices"][1]["content"]["content"][0]["asset"] = json!(bad_id);
    record["media"].as_array_mut().unwrap().push(json!({"id":bad_id,"data":"bad!!"}));
    app.open_import_bytes("broken.parrot.json", serde_json::to_vec(&broken).unwrap());
    assert!(app.toasts.iter().any(|(t, error)| *error && t.contains("Question 2") && t.contains("damaged")));
    assert!(app.store.banks.is_empty() && app.store.exams.is_empty());
    let media = root.path().join("media");
    assert!(!media.exists() || media.read_dir().unwrap().next().is_none());

    let mut legacy = file.clone();
    let rec = &mut legacy["questionBanks"][0]["record"];
    rec.as_object_mut().unwrap().remove("generator");
    let old = formats::detect_and_parse(&serde_json::to_vec(&legacy).unwrap(), "old.parrot.json").unwrap();
    assert!(old.questions[0].image.as_ref().unwrap().worksheet_alt.is_none());
    assert!(!old.questions[0].stem.contains("PRIVATE_ALT"));
    let model::Kind::Mc { answers } = &old.questions[1].kind else { panic!() };
    assert!(answers[1].image.as_ref().unwrap().worksheet_alt.is_none());
    assert!(answers[1].text.is_empty());
    let bytes = serde_json::to_vec(&file).unwrap();
    let parsed = formats::detect_and_parse(&bytes, "test.parrot.json").unwrap();
    let bank = app.finish_import(parsed, "test.parrot.json", "file", None);
    drop(app);

    let mut app = App::new_from(&egui::Context::default());
    let exam = &app.store.exams[0];
    let items = &exam.items;
    assert_eq!(items.len(), 3);
    assert!(items.iter().all(|it| it.bank_id == bank && it.page_break && it.worksheet));
    assert_eq!(items[0].question_id, items[2].question_id);
    let q = |i: usize| app.store.question(&bank, &items[i].question_id).unwrap();
    assert_eq!((q(0).points, q(1).points), (Some(2.75), Some(0.0)));
    let model::Kind::Mc { answers } = &q(0).kind else { panic!() };
    assert!(answers[1].correct && answers.iter().all(|a| a.locked));
    assert_eq!(vershion::layout::split_at_picture(&q(1).stem), Some(("Picture".into(), "After the graph".into())));
    assert!(answers[1].text.is_empty(), "a picture description must not become choice text");
    let picture = q(1).image.as_ref().unwrap();
    assert_eq!(answers[1].image.as_ref().unwrap().file, picture.file);
    assert!(store::media_exists(picture));
    assert_eq!((picture.width,picture.height), (32,12));

    // Opening a broken file must not replace the imported bank, exam or media.
    let saved = || ["banks.json","exams.json","imports.json"].map(|name| std::fs::read(root.path().join(name)).unwrap());
    let before = saved();
    file["exams"][0]["positions"][2]["workLines"] = json!(256);
    app.open_import_bytes("bad.parrot.json", serde_json::to_vec(&file).unwrap());
    assert!(app.toasts.iter().any(|(t, error)| *error && t.contains("Question 3")));
    assert_eq!(app.store.banks.len(), 1);
    assert_eq!(app.store.exams.len(), 1);
    assert_eq!(saved(), before);

    examui::headless_export(0, root.path()).unwrap();
    let pdf = std::fs::read(root.path().join("exam.pdf")).unwrap();
    let key = std::fs::read(root.path().join("key.pdf")).unwrap();
    assert_eq!(vershion::platform::render_pdf_pages(&pdf).unwrap().len(), 3);
    assert_eq!(vershion::platform::render_pdf_pages(&key).unwrap().len(), 1);
    let student = word(&root.path().join("exam.docx"));
    let key = word(&root.path().join("key.docx"));
    assert!(student.find("Choice").unwrap() < student.find("Picture</w:t>").unwrap());
    assert!(student.contains("0 points") && student.contains("2.75 points") && student.contains("5.5 points"));
    assert!(key.contains("KEY_ONLY") && !student.contains("KEY_ONLY"));
    assert!(!student.contains("PRIVATE_ALT") && !student.contains("CAPTION_ONLY"));
    assert_eq!(student.matches("For keyboard entry, choice B").count(), 2);
    assert_eq!(student.matches("For keyboard entry, picture 1").count(), 1);
    assert_eq!(student.matches("3. __________").count(), 2);
    assert!(student.contains("1. __________") && student.contains("2. __________"));
    assert!(!key.contains("For keyboard entry"));
    let doc = roxmltree::Document::parse(&student).unwrap();
    let body = doc.descendants().filter(|node| node.is_text()).filter_map(|node| node.text()).collect::<String>();
    assert!(body.contains("After the graph") && !body.contains("and a tick") && !body.contains("on the number line"));
    let descriptions = doc.descendants().filter(|n| n.tag_name().name() == "docPr")
        .map(|n| n.attribute("descr")).collect::<Vec<_>>();
    assert_eq!(descriptions, [Some(OPTION_DESCRIPTION), Some(DESCRIPTION), Some(OPTION_DESCRIPTION)]);
    assert_eq!(student.matches("<w:pageBreakBefore/>").count(), 2);
    assert_eq!(student.matches("<w:drawing>").count(), 3);
    assert_eq!(student.matches(r#"<w:trHeight w:val="461" w:hRule="exact"/>"#).count(), 4);
    assert_eq!(student.matches(r#"<w:trHeight w:val="360" w:hRule="exact"/>"#).count(), 3);
    assert_eq!(student.matches("<w:cantSplit/>").count(), 7);
    assert_eq!(student.matches("<w:insideH ").count(), 2);
    assert_eq!(student.matches("<w:insideV ").count(), 1);
    assert!(!key.contains("w:pageBreakBefore") && !key.contains("<w:drawing>") && !key.contains("w:trHeight"));
}
