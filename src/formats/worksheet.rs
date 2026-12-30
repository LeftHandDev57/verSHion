//! MyOpenSTEM writes a Test Parrot package with a *total* response area on each
//! position. Its teacher file must resolve as a whole. Generic packages (including
//! the old worksheet exporter without layout) keep the best-effort reader.
use super::{ImportDoc, arr, field_str, node_type, package_exam, set_choice_picture, tp_question};
use crate::model::{self, ExamItem, Kind, Question, ResponseSpace};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub(super) fn recognizes(package: &Value) -> bool {
    let generator = &package["generator"];
    field_str(generator, "name") == Some("MyOpenSTEM")
        && (field_str(generator, "version") == Some("3")
            || arr(package, "exams").iter().any(|exam| {
                arr(exam, "positions").iter().any(|p| {
                    ["workLines", "space", "pageBreak"].iter().any(|k| p.get(*k).is_some())
                })
            }))
}

fn position(pos: &Value, n: usize, question_id: &str) -> Result<ExamItem, String> {
    let mut item = ExamItem::new("", question_id);
    item.worksheet = true;
    if pos.get("workLines").is_some() || pos.get("space").is_some() {
        // A style alone does not request any additional rows. Leave the
        // placement's count at zero and remember the style for later edits.
        if let Some(lines) = pos.get("workLines") {
            item.work_lines = lines.as_u64().filter(|&v| v <= 23).ok_or_else(|| {
                format!("Question {n} needs a whole number of work lines from 0 to 23. Set Lines in MyOpenSTEM and export again.")
            })? as u8;
        }
        item.response_space = Some(match pos.get("space").map(Value::as_str) {
            None | Some(Some("lines")) => ResponseSpace::Lines,
            Some(Some("blank")) => ResponseSpace::Blank,
            Some(Some("grid")) => ResponseSpace::Grid,
            _ => return Err(format!("Question {n} has an unknown response space. Choose Ruled lines, Blank space or Square grid in MyOpenSTEM and export again.")),
        });
    }
    if let Some(page_break) = pos.get("pageBreak") {
        item.page_break = page_break.as_bool().ok_or_else(|| {
            format!("Question {n} has an invalid page break. Reset “Start on a new page” in MyOpenSTEM and export again.")
        })?;
    }
    Ok(item)
}

/// The native matching bank stores pairs in prompt order. Remember the source
/// word bank's permutation on the placement, so the sheet doesn't give away the
/// matches by listing the right sides in answer order.
fn matching_order(raw: &Value, q: &Question, n: usize) -> Result<Vec<usize>, String> {
    let Kind::Matching { pairs, distractors } = &q.kind else { return Ok(Vec::new()) };
    let words = arr(raw, "wordBank");
    let column = model::right_column(pairs, distractors);
    let mut ids = HashSet::new();
    if pairs.len() != arr(raw, "prompts").len() || pairs.len() < 2 || column.len() != words.len()
        || !(2..=26).contains(&words.len())
        || words.iter().any(|w| field_str(w, "id").is_none_or(|id| id.is_empty() || !ids.insert(id)))
    {
        return Err(format!("Question {n} needs at least two complete matches and 2–26 distinct choices. Check the matches in MyOpenSTEM and export again."));
    }
    words.iter().map(|w| {
        let word = super::doc_text(w);
        column.iter().position(|s| *s == word)
            .ok_or_else(|| format!("Question {n} has an incomplete word bank. Check the matching choices and export again."))
    }).collect()
}

fn score(value: &Value, n: usize) -> Result<f64, String> {
    value.as_f64().filter(|p| (0.0..=9998.0).contains(p)).ok_or_else(|| {
        format!("Question {n} needs a score from 0 to 9998. Check its points in MyOpenSTEM and export again.")
    })
}

/// Keep a label and ordinary prose together, without turning a table's first
/// cell, a heading, or an opening alignment fence into part of the label.
fn part_separator(body: &str) -> &'static str {
    use crate::richtext::{SegKind, segment};
    let lines: Vec<_> = body.lines().collect();
    match segment(&lines).first().map(|s| s.kind) {
        None => "",
        Some(SegKind::Para) => " ",
        // A numbered list must start a new paragraph in native markup.
        Some(SegKind::Numbered) => "\n\n",
        _ => "\n",
    }
}

fn preserve_parts(raw: &Value, parts: &mut [model::Part], n: usize) -> Result<(), String> {
    let source = arr(raw, "parts");
    if parts.len() > 30 || parts.len() != source.len() {
        return Err(format!("Question {n} needs simpler parts. Split it into questions with up to 30 parts and export again."));
    }
    let numeric = parts.len() > 26;
    for (i, (part, record)) in parts.iter_mut().zip(source).enumerate() {
        // Native parts have no separate score field. Keep the producer's
        // printable label, adding it here only if the package omitted it.
        if let Some(value) = record.get("points") {
            let label = model::PaperStyle::Standard.points_label(score(value, n)?);
            let blocks = super::children(&record["stem"]);
            let tagged = blocks.first().is_some_and(|p| p["worksheetPartPoints"] == true);
            let body = if tagged {
                let Some(rest) = part.stem.trim_start().strip_prefix(&label) else {
                    return Err(format!("Question {n}, part {} has conflicting point labels. Check the part scores in MyOpenSTEM and export again.", i + 1));
                };
                Some(rest.trim_start())
            } else {
                (!part.stem.trim_start().starts_with(&label)).then_some(part.stem.as_str())
            };
            if let Some(body) = body {
                let mut separator = part_separator(body);
                if separator == " " && blocks.get(usize::from(tagged)).is_some_and(|b| node_type(b) != "paragraph") {
                    separator = "\n";
                }
                part.stem = format!("{label}{separator}{body}");
            }
        }
        // Native part letters wrap after z. Give unscored blocks their own
        // label too, so the usual inline part prefix won't break the markup.
        let sep = if record.get("points").is_none() { part_separator(&part.stem) } else { " " };
        if numeric || sep.starts_with('\n') {
            let label = if numeric { format!("{})", i + 1) } else { model::PaperStyle::Standard.part_label(i) };
            part.stem = format!("{label}{sep}{}", part.stem);
        }
    }
    Ok(())
}

pub(super) fn parse(package: &Value, fallback_name: &str) -> Result<ImportDoc, String> {
    let hidden = "The worksheet has hidden content. Remove it in MyOpenSTEM before exporting this worksheet.";
    if is_hidden(package) { return Err(hidden.into()); }
    let mut questions = Vec::new();
    let mut lookup = HashMap::new();
    let mut name = "";
    let mut pictures = Vec::new();
    for entry in arr(package, "questionBanks") {
        let bank_id = field_str(entry, "id").filter(|s| !s.is_empty())
            .ok_or("A worksheet bank has no ID. Export the worksheet again from MyOpenSTEM.")?;
        let record = &entry["record"];
        let bank = &record["bank"];
        if [entry, record, bank].into_iter().any(is_hidden) { return Err(hidden.into()); }
        if name.is_empty() {
            name = field_str(bank, "name").unwrap_or("");
        }
        if arr(bank, "questions").is_empty() {
            return Err("A worksheet bank has no questions. Select questions in MyOpenSTEM and export again.".into());
        }
        let mut media = HashMap::new();
        for m in arr(record, "media") {
            if is_hidden(m) { return Err(hidden.into()); }
            let id = field_str(m, "id").filter(|s| !s.is_empty())
                .ok_or("A worksheet picture has no ID. Reinsert it in MyOpenSTEM and export again.")?;
            if media.insert(id, m).is_some() {
                return Err("Two pictures have the same ID. Replace the duplicate in MyOpenSTEM and export again.".into());
            }
        }
        let own = field_str(&record["generator"], "name") == Some("MyOpenSTEM")
            && field_str(&record["generator"], "version") == Some("3");
        let first_picture = pictures.len();
        for raw in arr(bank, "questions") {
            let n = questions.len() + 1;
            // Flattening must not shift a value to a different row or column.
            if unsupported_table(raw, false) {
                return Err(format!("Question {n} has merged or nested table cells. Split the cells into a simple table in MyOpenSTEM and export again, or print the original worksheet."));
            }
            // Use the native question mapper, but defer pictures until every position
            // and every picture slot has been checked. Never skip a broken question.
            let mut source = raw.clone();
            prepare_content(&mut source, n)?;
            if own { refresh_choice_hint(&mut source); }
            let (id, mut q) = tp_question(&source, &HashMap::new()).map_err(|_| {
                format!("Question {n} is incomplete or unsupported. Check its prompt and answer in MyOpenSTEM and export again.")
            })?;
            // A pictured option still has a placeholder at this point. An
            // empty option has neither printable text nor a picture.
            if let Kind::Mc { answers } = &q.kind
                && let Some(i) = answers.iter().position(|a| a.text.trim().is_empty())
            {
                return Err(format!("Question {n} has an empty choice {}. Add text or a picture in MyOpenSTEM and export again.", i + 1));
            }
            if let Some(points) = raw.get("points") {
                q.points = Some(score(points, n)?);
            }
            if let Kind::Multipart { parts } = &mut q.kind {
                preserve_parts(raw, parts, n)?;
            }
            let order = matching_order(raw, &q, n)?;
            if lookup.insert((bank_id, id), (q.id.clone(), order)).is_some() {
                return Err(format!("Question {n} repeats a question ID. Give each item its own ID in MyOpenSTEM and export again."));
            }
            collect_pictures(raw, &media, n, own, &mut pictures)?;
            questions.push(q);
        }
        let used: HashSet<_> = pictures[first_picture..].iter().filter_map(|p| field_str(p.media, "id")).collect();
        if used.len() != media.len() {
            return Err("The worksheet has unattached media. Put each picture in a prompt or choice in MyOpenSTEM, or remove unused media and export again.".into());
        }
    }
    let mut exams = Vec::new();
    for exam in arr(package, "exams") {
        if is_hidden(exam) { return Err(hidden.into()); }
        let title = field_str(exam, "name").filter(|s| !s.trim().is_empty())
            .ok_or("The worksheet needs a title. Name it in MyOpenSTEM and export again.")?;
        let mut items = Vec::new();
        for (i, pos) in arr(exam, "positions").iter().enumerate() {
            let n = i + 1;
            let reference = &pos["question"];
            if is_hidden(pos) || is_hidden(reference) {
                return Err(format!("Question {n} is hidden on this worksheet. Remove it in MyOpenSTEM and export again."));
            }
            let key = (field_str(reference, "bank").unwrap_or(""), field_str(reference, "question").unwrap_or("").to_string());
            let (qid, order) = lookup.get(&key).ok_or_else(|| {
                format!("Question {n} is missing from the worksheet bank. Restore it in MyOpenSTEM and export again.")
            })?;
            let mut item = position(pos, n, qid)?;
            item.answer_order = order.clone();
            items.push(item);
        }
        if items.is_empty() {
            return Err("The worksheet has no question positions. Select questions in MyOpenSTEM and export again.".into());
        }
        exams.push(package_exam(exam, title, items));
    }
    if exams.is_empty() {
        return Err("This worksheet has no test. Export a verSHion worksheet from MyOpenSTEM again.".into());
    }
    attach_pictures(&mut questions, pictures)?;
    let name = if name.trim().is_empty() { fallback_name } else { name };
    Ok(ImportDoc { name: name.to_string(), questions, exams })
}

struct Picture<'a> {
    number: usize,
    choice: Option<usize>,
    alt: Option<model::WorksheetPicture>,
    media: &'a Value,
}

fn unsupported_table(node: &Value, in_table: bool) -> bool {
    match node {
        Value::Array(a) => a.iter().any(|n| unsupported_table(n, in_table)),
        Value::Object(o) => {
            let table = node_type(node) == "table";
            (in_table && table)
                || (in_table && ["colspan", "rowspan"].iter().any(|k| o.get(*k).is_some_and(|v| v.as_u64() != Some(1))))
                || o.values().any(|n| unsupported_table(n, in_table || table))
        }
        _ => false,
    }
}

/// Count occurrences, including repeats of the same asset and nodes without a
/// usable asset ID. Only a main stem and each top-level MC choice have a picture
/// slot in both the native editor and the print model.
fn image_count(node: &Value) -> usize {
    match node {
        Value::Array(a) => a.iter().map(image_count).sum(),
        Value::Object(_) if matches!(node_type(node), "block-image" | "inline-image") => 1,
        Value::Object(o) => o.values().map(image_count).sum(),
        _ => 0,
    }
}

fn is_hidden(node: &Value) -> bool {
    node.get("hidden") == Some(&Value::Bool(true)) || node.get("visible") == Some(&Value::Bool(false))
}

// Arbitrary image metadata can contain instructor notes. Never flatten it
// into a marker where it could be printed when a media file goes missing.
fn prepare_content(node: &mut Value, n: usize) -> Result<(), String> {
    if is_hidden(node) {
        return Err(format!("Question {n} has hidden content. Remove it in MyOpenSTEM before exporting this worksheet."));
    }
    let picture = matches!(node_type(node), "block-image" | "inline-image");
    match node {
        Value::Array(a) => for child in a { prepare_content(child, n)?; },
        Value::Object(o) if picture => { o.remove("alt"); o.remove("caption"); }
        Value::Object(o) => for child in o.values_mut() { prepare_content(child, n)?; },
        _ => {}
    }
    Ok(())
}

// A package editor can change the selection mode without updating the
// generated instruction. Only replace an exact, tagged Studio instruction.
fn refresh_choice_hint(q: &mut Value) {
    if node_type(q) != "multiple-choice" { return; }
    let multiple = q["allowMultiple"] == true
        || arr(q, "choices").iter().filter(|c| c["correct"] == true).take(2).count() > 1;
    let Some(blocks) = q.pointer_mut("/stem/content").and_then(Value::as_array_mut) else { return };
    for block in blocks {
        if node_type(block) != "paragraph" || block["worksheetChoiceHint"] != true { continue; }
        let [run] = arr(block, "content") else { continue };
        if node_type(run) == "text" && run["marks"] == serde_json::json!(["italic"])
            && matches!(field_str(run, "text"), Some("Circle one." | "Circle all that apply."))
        {
            block["content"][0]["text"] = Value::from(if multiple { "Circle all that apply." } else { "Circle one." });
            break;
        }
    }
}

fn student_picture(node: &Value, own: bool, n: usize) -> Result<Option<model::WorksheetPicture>, String> {
    if !own { return Ok(None); }
    let description = field_str(node, "worksheetStudentAlt").map(str::trim).filter(|s| !s.is_empty());
    let Some(description) = description.filter(|_| node_type(node) == "block-image") else {
        if node.get("worksheetAnswerSpaces").is_some() {
            return Err(format!("Question {n} has numbered spaces without a described picture. Describe the picture in MyOpenSTEM and export again."));
        }
        return Ok(None);
    };
    let answer_spaces = match node.get("worksheetAnswerSpaces") {
        None => 0,
        Some(count) => count.as_u64().filter(|v| (1..=100).contains(v)).ok_or_else(|| {
            format!("Question {n} has invalid picture answer spaces. Set 1 to 100 spaces on the picture in MyOpenSTEM and export again.")
        })? as u8,
    };
    Ok(Some(model::WorksheetPicture { description: description.to_owned(), answer_spaces }))
}

fn collect_pictures<'a>(
    raw: &Value, media: &HashMap<&str, &'a Value>, n: usize, own: bool, pictures: &mut Vec<Picture<'a>>,
) -> Result<(), String> {
    let total = image_count(raw);
    if total == 0 { return Ok(()) }
    let start = pictures.len();
    let mut collect = |doc: &Value, choice: Option<usize>| -> Result<(), String> {
        let location = choice.map_or_else(|| "prompt".to_string(), |i| format!("choice {}", i + 1));
        match image_count(doc) {
            0 => return Ok(()),
            1 => {}
            _ => return Err(format!("Question {n} has multiple pictures in its {location}. Combine them into one picture in MyOpenSTEM and export again, or print the original worksheet.")),
        }
        // A table, blank answer or nested list can't retain a picture in its cell.
        let node = super::children(doc).iter().find(|b| matches!(node_type(b), "block-image" | "inline-image"))
            .or_else(|| super::children(doc).iter().filter(|b| node_type(b) == "paragraph")
                .flat_map(super::children).find(|c| node_type(c) == "inline-image"))
            .ok_or_else(|| format!("Question {n} has a nested picture in its {location}. Move it to its own paragraph in MyOpenSTEM and export again."))?;
        let entry = field_str(node, "asset").and_then(|id| media.get(id)).ok_or_else(|| {
            format!("Question {n} is missing the picture for its {location}. Reinsert it in MyOpenSTEM and export again.")
        })?;
        let alt = student_picture(node, own, n)?;
        pictures.push(Picture { number: n, choice, alt, media: entry });
        Ok(())
    };
    collect(&raw["stem"], None)?;
    if node_type(raw) == "multiple-choice" {
        for (i, c) in arr(raw, "choices").iter().enumerate() {
            collect(&c["content"], Some(i))?;
        }
    }
    if pictures.len() - start != total {
        return Err(format!("Question {n} has a picture in a part, match or answer key. Move it to the main prompt in MyOpenSTEM or print the original worksheet."));
    }
    Ok(())
}

fn attach_pictures(questions: &mut [Question], pictures: Vec<Picture<'_>>) -> Result<(), String> {
    use base64::Engine;
    use sha2::Digest;
    use crate::store;
    // Keep one compressed copy per picture until *all* payloads pass the
    // decoder. A malformed final choice must leave the local store untouched.
    let mut prepared = HashMap::new();
    let mut total = 0;
    for pic in &pictures {
        let n = pic.number;
        let id = field_str(pic.media, "id").unwrap_or_default();
        let bad = || format!("Question {n} has a missing or damaged picture. Replace it with a PNG or JPEG in MyOpenSTEM and export again.");
        let data = field_str(pic.media, "data").filter(|s| s.len() <= store::MAX_IMAGE_BYTES.div_ceil(3) * 4).ok_or_else(bad)?;
        if let Some((_, previous, _)) = prepared.get(id) {
            if *previous != data { return Err(bad()); }
            continue;
        }
        let bytes = base64::engine::general_purpose::STANDARD.decode(data).map_err(|_| bad())?;
        if !matches!(image::guess_format(&bytes), Ok(image::ImageFormat::Png | image::ImageFormat::Jpeg))
            || id != format!("sha256:{:x}", sha2::Sha256::digest(&bytes))
        {
            return Err(bad());
        }
        let image = store::prepare_image(&bytes).map_err(|_| bad())?;
        total += image.bytes.len();
        if total > store::MAX_IMAGE_BYTES {
            return Err(format!("Question {n} takes this worksheet over 32 MB of prepared pictures. Use smaller pictures or split the worksheet and export again."));
        }
        prepared.insert(id, (n, data, image));
    }
    let mut stored = HashMap::new();
    for (id, (n, _, image)) in prepared {
        let img = store::with_backend(|b| store::put_prepared_image_in(b, &image)).map_err(|_| {
            format!("Question {n} has a picture verSHion couldn't save. Some pictures may already be cached. Check disk space and reopen the worksheet.")
        })?;
        stored.insert(id, img);
    }
    for pic in pictures {
        let n = pic.number;
        let mut img = stored[field_str(pic.media, "id").unwrap_or_default()].clone();
        img.worksheet_alt = pic.alt;
        let q = &mut questions[n - 1];
        if let Some(i) = pic.choice {
            let Kind::Mc { answers } = &mut q.kind else { unreachable!() };
            set_choice_picture(&mut answers[i], img);
        } else {
            q.image = Some(img);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_studio_student_fields_can_describe_a_worksheet_picture() {
        let mut node = json!({"type":"block-image", "alt":"RAW", "caption":"CAPTION"});
        assert!(student_picture(&node, true, 1).unwrap().is_none());
        node["worksheetStudentAlt"] = json!("Student description");
        assert!(student_picture(&node, false, 1).unwrap().is_none());
        assert_eq!(student_picture(&node, true, 1).unwrap().unwrap().description, "Student description");
        for invalid in [json!(0), json!(101), json!("2"), json!(2.5), json!(true)] {
            node["worksheetAnswerSpaces"] = invalid;
            assert!(student_picture(&node, true, 1).is_err());
        }
        node["worksheetAnswerSpaces"] = json!(100);
        assert_eq!(student_picture(&node, true, 1).unwrap().unwrap().answer_spaces, 100);
        node["worksheetStudentAlt"] = json!(" ");
        assert!(student_picture(&node, true, 1).is_err());
        assert!(student_picture(&node, false, 1).unwrap().is_none());
        node["worksheetStudentAlt"] = json!("Student description");
        node["type"] = json!("inline-image");
        assert!(student_picture(&node, true, 1).is_err());
        node.as_object_mut().unwrap().remove("worksheetAnswerSpaces");
        assert!(student_picture(&node, true, 1).unwrap().is_none());
        prepare_content(&mut node, 1).unwrap();
        assert!(node.get("alt").is_none() && node.get("caption").is_none());
    }

    #[test]
    fn worksheet_hidden_nodes_are_rejected_and_only_stock_choice_hints_change() {
        for path in ["", "/stem", "/stem/content/0", "/choices/0", "/choices/0/content"] {
            for (field, value) in [("hidden", true), ("visible", false)] {
                let mut q = json!({"stem":{"content":[{"type":"paragraph"}]}, "choices":[{"content":{}}]});
                q.pointer_mut(path).unwrap()[field] = json!(value);
                assert!(prepare_content(&mut q, 7).unwrap_err().contains("Question 7"));
            }
        }
        let mut q = json!({"type":"multiple-choice","allowMultiple":true,"choices":[],
            "stem":{"content":[{"type":"paragraph","worksheetChoiceHint":true,
                "content":[{"type":"text","marks":["italic"],"text":"Circle one."}]}]}});
        let text = "/stem/content/0/content/0/text";
        refresh_choice_hint(&mut q);
        assert_eq!(q.pointer(text).unwrap(), "Circle all that apply.");
        q["allowMultiple"] = json!(false);
        refresh_choice_hint(&mut q);
        assert_eq!(q.pointer(text).unwrap(), "Circle one.");
        q["choices"] = json!([{"correct":true},{"correct":true}]);
        refresh_choice_hint(&mut q);
        assert_eq!(q.pointer(text).unwrap(), "Circle all that apply.");
        *q.pointer_mut(text).unwrap() = json!("My own instruction.");
        refresh_choice_hint(&mut q);
        assert_eq!(q.pointer(text).unwrap(), "My own instruction.");
    }

    fn worksheet() -> Value {
        let q = |id: &str, points: f64| json!({
            "id":id, "type":"short-answer", "points":points,
            "stem":{"type":"document","content":[{"type":"paragraph","content":[{"type":"text","text":id}]}]}
        });
        let pos = |id: &str, lines: u8, space: &str| json!({
            "question":{"bank":"b","question":id}, "workLines":lines,"space":space,"pageBreak":true
        });
        json!({
            "format":"test-parrot/package","generator":{"name":"MyOpenSTEM","version":"3"},
            "questionBanks":[{"id":"b","record":{"bank":{"name":"Layout","questions":[q("a",0.0),q("b",2.75)]}}}],
            "exams":[{"name":"Layout","positions":[pos("b",20,"lines"),pos("a",0,"blank"),pos("b",23,"grid")]}]
        })
    }

    fn read(v: &Value) -> Result<ImportDoc, String> {
        crate::formats::detect_and_parse(&serde_json::to_vec(v).unwrap(), "layout.parrot.json")
    }

    #[test]
    fn hidden_placements_and_containers_cannot_be_printed_as_visible() {
        for path in ["", "/questionBanks/0", "/questionBanks/0/record", "/questionBanks/0/record/bank",
                     "/exams/0", "/exams/0/positions/1", "/exams/0/positions/1/question"] {
            for (key, flag) in [("hidden", true), ("visible", false)] {
                let mut v = worksheet();
                v.pointer_mut(path).unwrap()[key] = json!(flag);
                assert!(read(&v).err().unwrap().contains("hidden"), "{path}");
                v.pointer_mut(path).unwrap()[key] = json!(!flag);
                assert!(read(&v).is_ok(), "{path}");
            }
        }
    }

    #[test]
    fn worksheet_positions_survive_reordering_repetition_and_store_serialization() {
        let doc = read(&worksheet()).unwrap();
        assert_eq!(doc.questions[0].points, Some(0.0));
        assert_eq!(doc.questions[1].points, Some(2.75));
        let exam = &doc.exams[0];
        assert_eq!(exam.page_margins(), model::Margins::all(18.0));
        assert_eq!(exam.paper_style, model::PaperStyle::Standard);
        let back: model::Exam = serde_json::from_slice(&serde_json::to_vec(exam).unwrap()).unwrap();
        for (i, (q, lines, space)) in [
            (1,20,ResponseSpace::Lines),(0,0,ResponseSpace::Blank),(1,23,ResponseSpace::Grid)
        ].into_iter().enumerate() {
            let item = &back.items[i];
            assert!(item.bank_id.is_empty());
            assert_eq!(item.question_id, doc.questions[q].id);
            assert!(item.page_break);
            assert_eq!((item.work_lines,item.response_space),(lines,Some(space)));
        }
    }

    #[test]
    fn worksheet_identity_survives_omitted_layout_and_a_style_alone_requests_no_rows() {
        let mut v = worksheet();
        let reference = json!({"bank":"b","question":"a"});
        v["exams"][0]["positions"] = json!([
            {"question":reference}, {"question":reference,"space":"grid"},
            {"question":reference,"workLines":1}, {"question":reference,"pageBreak":true}
        ]);
        let d = read(&v).unwrap();
        let back: model::Exam = serde_json::from_value(serde_json::to_value(&d.exams[0]).unwrap()).unwrap();
        let items = &back.items;
        assert!(items.iter().all(|it| it.worksheet && it.is_worksheet()));
        assert_eq!(items[0].response_space, None);
        assert!(!items[0].page_break);
        assert_eq!((items[1].response_space, items[1].work_lines), (Some(ResponseSpace::Grid), 0));
        assert_eq!((items[2].response_space, items[2].work_lines), (Some(ResponseSpace::Lines), 1));
        assert!(items[3].page_break && items[3].response_space.is_none());
    }

    #[test]
    fn generic_packages_old_worksheets_and_old_store_items_keep_their_defaults() {
        let mut v = worksheet();
        v["generator"]["name"] = json!("Other");
        v["exams"][0]["positions"][1]["workLines"] = json!(-99);
        v["exams"][0]["positions"][2]["question"]["question"] = json!("unresolved");
        let d = read(&v).unwrap();
        assert_eq!(d.questions[0].points, None);
        assert_eq!(d.exams[0].items.len(), 2);
        for it in &d.exams[0].items {
            assert!(!it.is_worksheet());
            assert_eq!(it.response_space, None);
            assert!(!it.page_break);
            assert_eq!(it.work_lines, 0);
        }
        v["generator"] = json!({"name":"MyOpenSTEM","version":"2"});
        v["exams"][0]["positions"] = json!([{"question":{"bank":"b","question":"a"}}]);
        let legacy = read(&v).unwrap();
        assert!(!legacy.exams[0].items[0].is_worksheet());
        assert_eq!(legacy.exams[0].items[0].response_space, None);
        assert_eq!(legacy.questions[0].points, None);
        let original = json!({"bank_id":"b","question_id":"q","work_lines":5});
        let it: ExamItem = serde_json::from_value(original.clone()).unwrap();
        assert_eq!(serde_json::to_value(&it).unwrap(), original);
    }

    #[test]
    fn worksheet_rejects_merged_or_nested_tables_before_flattening_them() {
        let mut v = worksheet();
        let cell = |s: &str| json!({"type":"table-cell", "rowspan":1, "colspan":1,
            "content":[{"type":"paragraph","content":[{"type":"text","text":s}]}]});
        let table = json!({"type":"table","content":[
            {"type":"table-row","content":[cell("Trial"),cell("10")]},
            {"type":"table-row","content":[cell("Other"),cell("20")]}]});
        v["questionBanks"][0]["record"]["bank"]["questions"][1]["stem"]["content"] = json!([table]);
        let d = read(&v).unwrap();
        assert!(d.questions[1].stem.contains("Trial") && d.questions[1].stem.contains("20"));
        for (field, value) in [("rowspan",json!(2)), ("colspan",json!(u64::MAX)),
            ("rowspan",json!("2")), ("content",json!([table]))] {
            let mut bad = v.clone();
            bad["questionBanks"][0]["record"]["bank"]["questions"][1]["stem"]["content"][0]
                ["content"][0]["content"][0][field] = value;
            let err = read(&bad).unwrap_err();
            assert!(err.contains("Question 2") && err.contains("simple table"), "{err}");
        }
    }

    #[test]
    fn bad_layout_or_reference_never_yields_a_partial_worksheet() {
        for (field, value, action) in [
            ("workLines", json!(24), "0 to 23"), ("workLines", json!(-1), "0 to 23"),
            ("workLines",json!(1.5),"0 to 23"), ("workLines",json!("3"),"0 to 23"),
            ("workLines",json!(u64::MAX),"0 to 23"), ("space",json!("unknown"),"Square grid"),
            ("space",json!(null),"Square grid"), ("pageBreak",json!(1),"Start on a new page"),
            ("question",json!({"bank":"b","question":"gone"}),"Restore")
        ] {
            let mut v = worksheet();
            v["exams"][0]["positions"][1][field] = value;
            let err = read(&v).unwrap_err();
            assert!(err.contains("Question 2") && err.contains(action), "{err}");
        }
        let mut v = worksheet();
        v["questionBanks"][0]["record"]["bank"]["questions"][1]["type"] = json!("unknown");
        assert!(read(&v).unwrap_err().contains("Question 2"));
        let mut v = worksheet();
        v["questionBanks"][0]["record"]["bank"]["questions"][1]["id"] = json!("a");
        assert!(read(&v).unwrap_err().contains("repeats"));
    }

    #[test]
    fn worksheet_scores_and_part_labels_are_retained_once() {
        let mut v = worksheet();
        let q = &mut v["questionBanks"][0]["record"]["bank"]["questions"][1];
        q["type"] = json!("multipart");
        q["points"] = json!(9998);
        let part = |label: &str, points: f64| json!({
            "stem":{"type":"document","content":[{"type":"paragraph","content":[{"type":"text","text":label}]}]},
            "points":points, "suggestedAnswer":{}
        });
        q["parts"] = json!([part("(1 point)", 1.0), part("Next", 9997.0)]);
        q["parts"][0]["stem"]["content"][0]["worksheetPartPoints"] = json!(true);
        q["parts"][0]["stem"]["content"].as_array_mut().unwrap()
            .push(json!({"type":"paragraph","content":[{"type":"text","text":"First"}]}));
        let parsed = read(&v).unwrap();
        assert_eq!(parsed.questions[1].points, Some(9998.0));
        let Kind::Multipart { parts } = &parsed.questions[1].kind else { panic!() };
        assert_eq!(parts[0].stem, "(1 point) First");
        assert_eq!(parts[1].stem, "(9997 points) Next");
        let mut centered = v.clone();
        centered["questionBanks"][0]["record"]["bank"]["questions"][1]["parts"][0]["stem"]["content"][1]
            ["attrs"] = json!({"textAlign":"center"});
        let parsed = read(&centered).unwrap();
        let Kind::Multipart { parts } = &parsed.questions[1].kind else { panic!() };
        assert_eq!(parts[0].stem, "(1 point)\n::: center\nFirst\n:::");
        let unscored = &mut centered["questionBanks"][0]["record"]["bank"]["questions"][1]["parts"][0];
        unscored.as_object_mut().unwrap().remove("points");
        unscored["stem"]["content"].as_array_mut().unwrap().remove(0);
        let parsed = read(&centered).unwrap();
        let Kind::Multipart { parts } = &parsed.questions[1].kind else { panic!() };
        assert_eq!(parts[0].stem, "a.\n::: center\nFirst\n:::");
        let q = &mut v["questionBanks"][0]["record"]["bank"]["questions"][1];
        q["parts"][0]["points"] = json!(2);
        assert!(read(&v).unwrap_err().contains("part 1"));
        for invalid in [json!(-1), json!(9999), json!("2")] {
            v["questionBanks"][0]["record"]["bank"]["questions"][1]["points"] = invalid;
            assert!(read(&v).unwrap_err().contains("0 to 9998"));
        }
    }

    #[test]
    fn empty_worksheet_choice_is_reported_before_it_can_be_printed() {
        let mut v = worksheet();
        let q = &mut v["questionBanks"][0]["record"]["bank"]["questions"][1];
        q["type"] = json!("multiple-choice");
        q["choices"] = json!([
            {"content":q["stem"],"correct":true},
            {"content":{"type":"document","content":[]},"correct":false}
        ]);
        let msg = read(&v).unwrap_err();
        assert!(msg.contains("Question 2") && msg.contains("empty choice 2"));
    }

    #[test]
    fn unsupported_or_unreadable_pictures_report_the_affected_question_and_remedy() {
        let pic = json!({"type":"block-image","asset":"sha256:missing"});
        let mut v = worksheet();
        let q = &mut v["questionBanks"][0]["record"]["bank"]["questions"][1];
        q["stem"]["content"] = json!([pic,pic]);
        let error = read(&v).unwrap_err();
        assert!(error.contains("Question 2") && error.contains("Combine"));
        let q = &mut v["questionBanks"][0]["record"]["bank"]["questions"][1];
        q["stem"]["content"] = json!([pic]);
        assert!(read(&v).unwrap_err().contains("Reinsert"));
        v["questionBanks"][0]["record"]["media"] = json!([{"id":"sha256:missing","data":"eA=="}]);
        assert!(read(&v).unwrap_err().contains("damaged"));
        let q = &mut v["questionBanks"][0]["record"]["bank"]["questions"][1];
        q["stem"]["content"] = json!([]);
        assert!(read(&v).unwrap_err().contains("unattached media"));
        let q = &mut v["questionBanks"][0]["record"]["bank"]["questions"][1];
        q["type"] = json!("multiple-choice");
        q["choices"] = json!([{"content":{"type":"document","content":[pic,pic]}}]);
        assert!(read(&v).unwrap_err().contains("choice 1"));
        let q = &mut v["questionBanks"][0]["record"]["bank"]["questions"][1];
        q["type"] = json!("multipart");
        q.as_object_mut().unwrap().remove("choices");
        q["parts"] = json!([{"stem":{"type":"document","content":[pic]},"suggestedAnswer":{}}]);
        assert!(read(&v).unwrap_err().contains("Move it to the main prompt"));
    }
}
