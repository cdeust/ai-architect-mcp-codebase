use super::*;
/// FUZZ=dir: writes dir.got, `path line name -> target` with `?` when likely.
#[test]
fn zz() {
    let Ok(dir) = std::env::var("FUZZ") else { return };
    let root = std::path::PathBuf::from(&dir);
    let (mut open, mut files) = (vec![root.clone()], Vec::new());
    while let Some(at) = open.pop() {
        for it in std::fs::read_dir(at).unwrap() {
            let it = it.unwrap().path();
            if it.is_dir() { open.push(it) } else if it.extension().is_some_and(|it| it == "java") {
                let text = std::fs::read_to_string(&it).unwrap();
                files.push((it.strip_prefix(&root).unwrap().to_str().unwrap().to_owned(), text));
            }
        }
    }
    if let Ok(release) = std::env::var("POM") {
        files.push(("pom.xml".into(), format!("<project><artifactId>m</artifactId><properties><maven.compiler.release>{release}</maven.compiler.release></properties></project>")));
    }
    files.sort();
    let sources: Vec<(&str, &str)> = files.iter().map(|it| (&*it.0, &*it.1)).collect();
    let (found, sites, nodes) = resolved(&sources);
    let mut out = String::new();
    let mut lines: Vec<(String, u64, u32, String)> = Vec::new();
    for (path, site) in &sites {
        let number = site.qualified_name.rsplit_once('#').and_then(|it| it.1.parse::<u32>().ok()).unwrap();
        let text = match found.answers[path].get(&number) {
            Some(Answer::Node { id, certain, .. }) => format!("{}:{}{}", id.split("::").next().unwrap(), nodes[id.as_str()], if *certain { "" } else { "?" }),
            Some(Answer::Outside { proved: true }) => "-".into(),
            Some(Answer::Outside { proved: false }) => "-?".into(),
            Some(Answer::Generated) => "generated?".into(),
            _ => "??".into(),
        };
        lines.push((path.clone(), site.start_line, number, format!("{} {} {} -> {text}", path, site.start_line, site.name)));
    }
    lines.sort();
    for it in lines { out.push_str(&it.3); out.push('\n'); }
    std::fs::write(std::env::var("GOT").unwrap_or(format!("{dir}.got")), out).unwrap();
}
