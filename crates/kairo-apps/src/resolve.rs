//! Turning what people say ("notepad", "the browser") into an installed app.

use crate::App;

/// Common names → apps that fill that role, best first, across Linux desktops and Windows.
const SYNONYMS: &[(&[&str], &[&str])] = &[
    (
        &[
            "notepad",
            "text editor",
            "editor",
            "gedit",
            "notes editor",
            "textedit",
        ],
        &[
            "Text Editor",
            "gedit",
            "Kate",
            "KWrite",
            "Mousepad",
            "Pluma",
            "Xed",
            "Notepad",
        ],
    ),
    (
        &["calculator", "calc"],
        &["Calculator", "KCalc", "Galculator", "Qalculate!"],
    ),
    (
        &[
            "terminal",
            "cmd",
            "command prompt",
            "console",
            "shell",
            "powershell",
            "bash",
        ],
        &[
            "Terminal",
            "Ptyxis",
            "GNOME Terminal",
            "Konsole",
            "Xfce Terminal",
            "Windows Terminal",
            "Command Prompt",
            "PowerShell",
            "XTerm",
        ],
    ),
    (
        &[
            "file explorer",
            "explorer",
            "files",
            "file manager",
            "finder",
            "nautilus",
        ],
        &[
            "Files",
            "Nautilus",
            "Dolphin",
            "Thunar",
            "Nemo",
            "Caja",
            "File Explorer",
        ],
    ),
    (
        &["browser", "web browser", "internet", "web"],
        &[
            "Firefox",
            "Firefox Web Browser",
            "Google Chrome",
            "Chromium",
            "Brave",
            "Microsoft Edge",
        ],
    ),
    (&["chrome"], &["Google Chrome", "Chromium"]),
    (&["edge"], &["Microsoft Edge"]),
    (
        &["word", "ms word", "microsoft word", "writer"],
        &["LibreOffice Writer", "Word", "Microsoft Word"],
    ),
    (
        &["excel", "ms excel", "spreadsheet", "spreadsheets"],
        &["LibreOffice Calc", "Excel", "Microsoft Excel"],
    ),
    (
        &["powerpoint", "slides", "presentation"],
        &["LibreOffice Impress", "PowerPoint", "Microsoft PowerPoint"],
    ),
    (
        &["paint", "mspaint", "drawing"],
        &["Drawing", "Pinta", "KolourPaint", "Paint", "GIMP"],
    ),
    (
        &[
            "settings",
            "control panel",
            "system settings",
            "preferences",
        ],
        &["Settings", "System Settings", "Control Panel"],
    ),
    (
        &[
            "task manager",
            "system monitor",
            "activity monitor",
            "processes",
        ],
        &["System Monitor", "Resources", "Task Manager", "KSysGuard"],
    ),
    (
        &["photos", "image viewer", "pictures", "photo viewer"],
        &[
            "Image Viewer",
            "Loupe",
            "Eye of GNOME",
            "Photos",
            "Shotwell",
            "Gwenview",
        ],
    ),
    (
        &["music", "music player"],
        &["Rhythmbox", "Music", "Lollypop", "Elisa"],
    ),
    (
        &["video", "videos", "video player", "movies"],
        &[
            "Videos",
            "Totem",
            "Celluloid",
            "VLC media player",
            "Media Player",
        ],
    ),
    (
        &["mail", "email", "e-mail"],
        &["Thunderbird", "Evolution", "Geary", "Outlook", "Mail"],
    ),
    (
        &["vscode", "vs code", "code", "visual studio code"],
        &["Visual Studio Code", "Code", "VSCodium"],
    ),
    (
        &["screenshot", "snipping tool"],
        &["Screenshot", "Snipping Tool", "Spectacle", "Flameshot"],
    ),
];

/// Does the user just mean "a web browser" ("browser", "the internet")?
pub fn means_a_browser(query: &str) -> bool {
    let q = query.trim().trim_matches('"').trim_start_matches("the ");
    [
        "browser",
        "web browser",
        "internet",
        "web",
        "default browser",
    ]
    .iter()
    .any(|n| eq(n, q))
}

fn eq(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// Find the installed app the user most likely means.
pub fn resolve<'a>(apps: &'a [App], query: &str) -> Option<&'a App> {
    let q = query.trim().trim_matches('"').to_lowercase();
    if q.is_empty() {
        return None;
    }
    // 1. Exact name.
    if let Some(a) = apps.iter().find(|a| eq(&a.name, &q)) {
        return Some(a);
    }
    // 2. A common name for a role ("notepad" → the text editor that's installed).
    //    Exact app names win over generic names: on Ubuntu "Text Editor" is GNOME's
    //    editor, while code editors may also call themselves "Text Editor" generically.
    for (names, wanted) in SYNONYMS {
        if names.iter().any(|n| eq(n, &q)) {
            for w in *wanted {
                if let Some(a) = apps.iter().find(|a| eq(&a.name, w)) {
                    return Some(a);
                }
            }
            for w in *wanted {
                if let Some(a) = apps
                    .iter()
                    .find(|a| a.generic.as_deref().is_some_and(|g| eq(g, w)))
                {
                    return Some(a);
                }
            }
        }
    }
    // 3. Generic name ("Web Browser").
    if let Some(a) = apps
        .iter()
        .find(|a| a.generic.as_deref().is_some_and(|g| eq(g, &q)))
    {
        return Some(a);
    }
    // 4. Name starts with the query, or one of its words does ("fire" → Firefox,
    //    "office" → "LibreOffice Writer" no, but "writer" → it). Never mid-word:
    //    "word" must not match "Passwords".
    if let Some(a) = apps.iter().find(|a| a.name.to_lowercase().starts_with(&q)) {
        return Some(a);
    }
    if q.len() >= 3 {
        let word_start = |name: &str| {
            name.to_lowercase()
                .split(|c: char| !c.is_alphanumeric())
                .any(|w| w.starts_with(&q))
        };
        if let Some(a) = apps.iter().find(|a| word_start(&a.name)) {
            return Some(a);
        }
        if let Some(a) = apps.iter().find(|a| a.keywords.iter().any(|k| eq(k, &q))) {
            return Some(a);
        }
    }
    // 5. The query mentions an app by name ("open the firefox browser").
    apps.iter()
        .filter(|a| a.name.len() >= 4 && q.contains(&a.name.to_lowercase()))
        .max_by_key(|a| a.name.len())
}

/// Up to `n` installed apps sharing a word with the query, for "did you mean…".
pub fn suggest(apps: &[App], query: &str, n: usize) -> Vec<String> {
    let words: Vec<String> = query
        .to_lowercase()
        .split_whitespace()
        .filter(|w| w.len() >= 3)
        .map(str::to_string)
        .collect();
    apps.iter()
        .filter(|a| {
            let hay = format!(
                "{} {} {}",
                a.name,
                a.generic.clone().unwrap_or_default(),
                a.keywords.join(" ")
            )
            .to_lowercase();
            // Word starts only: "word" must not suggest "Passwords".
            let hay_words: Vec<&str> = hay.split(|c: char| !c.is_alphanumeric()).collect();
            words
                .iter()
                .any(|w| hay_words.iter().any(|h| h.starts_with(w.as_str())))
        })
        .take(n)
        .map(|a| a.name.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Launch;

    fn app(name: &str, generic: Option<&str>, keywords: &[&str]) -> App {
        App {
            name: name.into(),
            generic: generic.map(str::to_string),
            keywords: keywords.iter().map(|k| k.to_string()).collect(),
            launch: Launch::Shell(name.into()),
        }
    }

    fn ubuntu() -> Vec<App> {
        vec![
            app("Files", None, &["folder", "manager", "explore"]),
            app("Firefox", Some("Web Browser"), &["internet", "www"]),
            app(
                "LibreOffice Writer",
                Some("Word Processor"),
                &["text", "document"],
            ),
            app("Text Editor", None, &["text", "editor", "plain"]),
            app("Terminal", None, &["shell", "prompt", "command"]),
            app("Visual Studio Code", Some("Text Editor"), &["vscode"]),
        ]
    }

    #[test]
    fn notepad_opens_the_text_editor_not_files() {
        let apps = ubuntu();
        assert_eq!(resolve(&apps, "notepad").unwrap().name, "Text Editor");
        assert_eq!(resolve(&apps, "Notepad").unwrap().name, "Text Editor");
    }

    #[test]
    fn common_names_map_to_installed_apps() {
        let apps = ubuntu();
        assert_eq!(resolve(&apps, "word").unwrap().name, "LibreOffice Writer");
        assert_eq!(resolve(&apps, "browser").unwrap().name, "Firefox");
        assert!(means_a_browser("the browser") && means_a_browser("Web Browser"));
        assert!(!means_a_browser("Brave Web Browser"));
        assert_eq!(resolve(&apps, "cmd").unwrap().name, "Terminal");
        assert_eq!(resolve(&apps, "file explorer").unwrap().name, "Files");
        assert_eq!(
            resolve(&apps, "vs code").unwrap().name,
            "Visual Studio Code"
        );
        assert_eq!(resolve(&apps, "Web Browser").unwrap().name, "Firefox");
        assert_eq!(resolve(&apps, "fire").unwrap().name, "Firefox");
        assert_eq!(
            resolve(&apps, "open the firefox please").unwrap().name,
            "Firefox"
        );
    }

    #[test]
    fn real_ubuntu_pitfalls() {
        // Found on a real machine: a code editor whose *generic* name is "Text Editor"
        // sorts first, and "word" appears inside "Passwords".
        let apps = vec![
            app("Antigravity", Some("Text Editor"), &["vscode"]),
            app("Passwords and Keys", None, &["password", "keyring"]),
            app("Text Editor", None, &["text", "editor"]),
        ];
        assert_eq!(resolve(&apps, "notepad").unwrap().name, "Text Editor");
        assert!(
            resolve(&apps, "word").is_none(),
            "must not open Passwords and Keys"
        );
        assert_eq!(resolve(&apps, "keys").unwrap().name, "Passwords and Keys");
    }

    #[test]
    fn unknown_apps_get_suggestions_not_a_random_pick() {
        let apps = ubuntu();
        assert!(resolve(&apps, "Photoshop").is_none());
        assert_eq!(
            suggest(&apps, "text thing", 5),
            vec!["LibreOffice Writer", "Text Editor", "Visual Studio Code"]
        );
    }
}
