//! Turns docs/ into the GitHub wiki: one page for each doc, a sidebar, and a footer.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use regex_lite::{Captures, Regex};

/// Each doc and its page on the wiki. The sidebar uses this order.
const PAGES: [(&str, &str); 9] = [
    ("README.md", "Home"),
    ("players.md", "For-Players"),
    ("storyguide.md", "For-the-Storyguide"),
    ("character-template.md", "Character-Template"),
    ("rules.md", "Rules"),
    ("roster.md", "Roster"),
    ("permissions.md", "Identity-and-Permissions"),
    ("hosting.md", "Installing-and-Hosting"),
    ("roadmap.md", "Roadmap"),
];

const SIDEBAR: [(&str, &[&str]); 3] = [
    (
        "Using the Bot",
        &["players.md", "storyguide.md", "character-template.md"],
    ),
    ("Reference", &["rules.md", "roster.md", "permissions.md"]),
    ("Running the Bot", &["hosting.md", "roadmap.md"]),
];

fn page(doc: &str) -> Option<&'static str> {
    PAGES
        .iter()
        .find(|(name, _)| *name == doc)
        .map(|(_, page)| *page)
}

/// Links to other docs become wiki links, and links to anything else in the repository become full ones.
fn rewrite_links(text: &str, repo: &str) -> String {
    let link = Regex::new(r"\]\(([^)\s]+)\)").unwrap();
    let fix = |found: &Captures<'_>| {
        let target = &found[1];
        if ["http://", "https://", "#", "mailto:"]
            .iter()
            .any(|start| target.starts_with(start))
        {
            return found[0].to_string();
        }
        let (path, anchor) = target
            .find('#')
            .map_or((target, ""), |at| target.split_at(at));
        if path.starts_with("images/") {
            return format!("](https://raw.githubusercontent.com/{repo}/main/docs/{path})");
        }
        if let Some(page) = page(path.trim_start_matches("./")) {
            return format!("]({page}{anchor})");
        }
        let mut path = path;
        while let Some(rest) = path.strip_prefix("../").or(path.strip_prefix("./")) {
            path = rest;
        }
        format!("](https://github.com/{repo}/blob/main/{path}{anchor})")
    };
    link.replace_all(text, fix).into_owned()
}

pub fn build(docs: &Path, wiki: &Path, repo: &str) -> Result<(), String> {
    let markdown = |folder: &Path| -> Result<Vec<String>, String> {
        let files = fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let names = files.filter_map(|f| f.ok()?.file_name().into_string().ok());
        Ok(names.filter(|name| name.ends_with(".md")).collect())
    };
    for doc in markdown(docs)? {
        if page(&doc).is_none() {
            return Err(format!(
                "docs/{doc} isn't in the page list in tools/src/wiki.rs, so the wiki would miss it."
            ));
        }
    }
    let save = |name: &str, text: String| {
        fs::write(wiki.join(name), text).map_err(|e| format!("{name}: {e}"))
    };
    fs::create_dir_all(wiki).map_err(|e| e.to_string())?;
    let mut written: HashSet<String> = ["_Sidebar.md", "_Footer.md"].map(String::from).into();
    for (doc, page) in PAGES {
        let text = fs::read_to_string(docs.join(doc)).map_err(|e| format!("docs/{doc}: {e}"))?;
        let mut text = rewrite_links(&text, repo);
        if page == "Home" {
            text = text.replacen("# Storypath Roller Docs", "# Storypath Roller", 1);
            text += &format!(
                "\nThe code, setup files, and character template are in the [repository](https://github.com/{repo}).\n"
            );
        }
        save(&format!("{page}.md"), text)?;
        written.insert(format!("{page}.md"));
    }
    let mut sidebar = String::from("**[Home](Home)**\n\n");
    for (group, docs) in SIDEBAR {
        sidebar += &format!("**{group}**\n\n");
        for page in docs.iter().filter_map(|doc| page(doc)) {
            sidebar += &format!("- [{}]({page})\n", page.replace('-', " "));
        }
        sidebar.push('\n');
    }
    sidebar += &format!("**[Code on GitHub](https://github.com/{repo})**\n");
    save("_Sidebar.md", sidebar)?;
    let footer = format!(
        "These pages are built from the [`docs/` folder](https://github.com/{repo}/tree/main/docs). Edit them there. \
         Changes made here in the wiki get replaced on the next update.\n"
    );
    save("_Footer.md", footer)?;
    for old in markdown(wiki)?
        .iter()
        .filter(|name| !written.contains(*name))
    {
        fs::remove_file(wiki.join(old)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_go_to_the_right_place() {
        let fixed = |link: &str| rewrite_links(&format!("[x]({link})"), "a/b");
        assert_eq!(fixed("rules.md#dice"), "[x](Rules#dice)");
        assert_eq!(fixed("README.md"), "[x](Home)");
        assert_eq!(
            fixed("../README.md"),
            "[x](https://github.com/a/b/blob/main/README.md)"
        );
        assert_eq!(
            fixed("../examples/mara.yaml"),
            "[x](https://github.com/a/b/blob/main/examples/mara.yaml)"
        );
        assert_eq!(
            fixed("images/roll.gif"),
            "[x](https://raw.githubusercontent.com/a/b/main/docs/images/roll.gif)"
        );
        assert_eq!(
            fixed("https://example.com/#x"),
            "[x](https://example.com/#x)"
        );
        assert_eq!(fixed("#here"), "[x](#here)");
    }

    #[test]
    fn every_doc_gets_a_page() {
        let docs = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../docs"));
        let folder = std::env::temp_dir().join(format!("wiki-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("Old-Page.md"), "gone").unwrap();
        build(docs, &folder, "a/b").unwrap();
        let sidebar = fs::read_to_string(folder.join("_Sidebar.md")).unwrap();
        for (_, page) in PAGES {
            assert!(folder.join(format!("{page}.md")).exists());
            assert!(
                sidebar.contains(&format!("]({page})")),
                "{page} isn't in the sidebar"
            );
        }
        assert!(!folder.join("Old-Page.md").exists());
        // A doc nobody listed stops the build.
        let extra = folder.join("docs");
        fs::create_dir_all(&extra).unwrap();
        fs::write(extra.join("new.md"), "").unwrap();
        assert!(
            build(&extra, &folder, "a/b")
                .unwrap_err()
                .contains("new.md")
        );
        fs::remove_dir_all(folder).unwrap();
    }
}
