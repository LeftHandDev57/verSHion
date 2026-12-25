//! Local figure bridge. The default protocol matches documentaSHion's stdin and --describe.
use serde_json::{Value as J, json};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use vershion::figures::{self, Kind, Value, science};
fn value(v: &Value) -> J {
    match v {
        Value::B(b) => json!(b),
        Value::I(i) => json!(i),
        Value::F(f) => json!(f),
        Value::S(s) => json!(s),
    }
}
fn kind(k: &Kind) -> String {
    match k {
        Kind::Float { min, max, .. } => format!("number {min}..{max}"),
        Kind::Int { min, max } => format!("integer {min}..{max}"),
        Kind::Bool => "true|false".into(),
        Kind::Choice(v) => v.join("|"),
        Kind::Color(v) => format!("colour {}", v.join("|")),
        Kind::Text => "text".into(),
        Kind::Long => "long text".into(),
        Kind::List => "list".into(),
        Kind::Data { columns } => format!("data, {columns} columns"),
    }
}
fn main() {
    if let Err(e) = run() {
        eprintln!("vershion-figure: {e}");
        std::process::exit(1);
    }
}
fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let mode = args.first().map(String::as_str).unwrap_or("");
    let registry = figures::registry();
    if matches!(mode, "--catalog" | "--describe") {
        let mut catalog = vec![];
        for d in registry {
            if args.len() > 1 && !args[1..].iter().any(|id| id == d.id) {
                continue;
            }
            let mut params = vec![];
            for pd in (d.params)() {
                let t = kind(&pd.kind);
                let v = value(&pd.default);
                if mode == "--describe" {
                    println!("{}\t{}\t{}\t{}\t{}", d.id, pd.key, t, v, pd.label);
                }
                params.push(
                    json!({"key":pd.key,"type":t,"default":v,"label":pd.label,"hint":pd.hint}),
                );
            }
            catalog.push(json!({"id":d.id,"subject":d.subject.name(),"title":d.title,"description":d.blurb,"params":params,"answer_pair":figures::has_answer_pair(&d)}));
        }
        if mode == "--catalog" {
            println!("{}", json!(catalog));
        }
        return Ok(());
    }
    if !matches!(mode, "" | "--audit" | "--png") {
        return Err("Use --catalog, --describe, --audit, --png or no flags.".into());
    }
    let mut buf = String::new();
    std::io::stdin()
        .take(2_000_001)
        .read_to_string(&mut buf)
        .map_err(|e| e.to_string())?;
    if buf.len() > 2_000_000 {
        return Err("Request too large".into());
    }
    let req: J = serde_json::from_str(&buf).map_err(|e| e.to_string())?;
    let id = req["id"].as_str().ok_or("Supply a figure id")?;
    let def = registry
        .into_iter()
        .find(|d| d.id == id)
        .ok_or("Unknown figure id")?;
    let defs = (def.params)();
    let mut p = figures::start_params(&def);
    if let Some(params) = req.get("params") {
        for (key, v) in params.as_object().ok_or("Expected a parameter object")? {
            let d = defs
                .iter()
                .find(|a| a.key == key)
                .ok_or_else(|| format!("Unknown parameter {key}"))?;
            let err = || format!("Invalid {id}.{key}");
            let val = match &d.kind {
                Kind::Bool => Value::B(v.as_bool().ok_or_else(err)?),
                Kind::Int { min, max } => {
                    let n = v
                        .as_i64()
                        .or_else(|| v.as_f64().filter(|f| f.fract() == 0.).map(|f| f as i64))
                        .ok_or_else(err)?;
                    if n < *min || n > *max {
                        return Err(err());
                    }
                    Value::I(n)
                }
                Kind::Float { min, max, .. } => {
                    let n = v.as_f64().ok_or_else(err)?;
                    if n < *min || n > *max {
                        return Err(err());
                    }
                    Value::F(n)
                }
                Kind::Choice(opts) => Value::S(
                    v.as_str()
                        .filter(|s| opts.contains(s))
                        .ok_or_else(err)?
                        .to_string(),
                ),
                _ => Value::S(
                    v.as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| v.to_string()),
                ),
            };
            p.0.insert(key.clone(), val);
        }
    }
    p.normalize(&defs, false);
    let mut route = "native";
    if id == "molecular-structure" {
        if p.s("drawing").is_empty()
            && (p.s("source") != "CC(C)O" || req["params"].get("source").is_some())
        {
            let paths = vershion::science_molecule::prepare_molecule(p.s("source"))?;
            p.set_s("drawing", &paths);
            route = "RDKit";
        } else {
            route = "saved RDKit paths";
        }
    }
    if let Some(result) = science::check(id, &p) {
        result?;
    }
    let svg = if mode.is_empty() {
        (def.render)(&p)
    } else {
        def.svg(&p)
    };
    if mode == "--png" {
        return std::io::stdout()
            .write_all(&figures::to_png(&svg, 1.)?)
            .map_err(|e| e.to_string());
    }
    if !mode.is_empty() || science::known(id) {
        figures::validate_svg(&svg)?;
        let edges = figures::clip::find(&svg).ok_or("SVG layout failed")?;
        if edges.is_clipped() {
            return Err(figures::clip::describe(&edges));
        }
        let labels = science::collisions(&svg)?;
        if !labels.is_empty() && science::known(id) {
            return Err(labels.join(", "));
        }
        if mode == "--audit" {
            let params: serde_json::Map<_, _> =
                p.0.iter().map(|(k, v)| (k.clone(), value(v))).collect();
            println!(
                "{}",
                json!({"id":id,"params":params,"route":route,"source":req["source"],"model_route":req["model_route"],"svg_sha256":format!("{:x}",Sha256::digest(svg.as_bytes())),"checks":{"raster":true,"clipping":false,"label_overlaps":labels,"notes":figures::notes_for(id,&p)},"review":"pending","svg":svg})
            );
            return Ok(());
        }
    }
    print!("{svg}");
    Ok(())
}
