use std::collections::HashMap;
use std::sync::OnceLock;

// The UI language type is owned by the engine (`game::language`) so every
// port shares one `Lang`; the romfs translation *tables* stay here because
// they are loaded from platform files at runtime.
pub use rabuka_engine::game::language::Lang;

// Locales are compiled into the binary rather than read from romfs at boot.
// They are immutable build inputs, so four FS round-trips on the critical path
// bought nothing — and on a 3dsx those reads go through the SelfNCCH archive,
// which is exactly where boot used to stall before the first frame. Baking
// them in removes that dependency completely and makes parsing the only cost.
const EN_JSON: &str = include_str!("../romfs/locales/en.json");
const JP_JSON: &str = include_str!("../romfs/locales/jp.json");
const NAMES_JSON: &str = include_str!("../romfs/locales/names.json");
const ABILITY_EN_JSON: &str = include_str!("../romfs/locales/ability_en.json");

struct Translations {
    en: HashMap<String, String>,
    jp: HashMap<String, String>,
    names: HashMap<String, String>,
}

static I18N: OnceLock<Translations> = OnceLock::new();

/// English ability text is 537 KB and only needed once ability text is drawn.
/// Keeping it out of `init()` keeps the boot path to ~20 KB of JSON; it is
/// parsed from the already-resident string on first use.
static ABILITY_EN: OnceLock<HashMap<String, String>> = OnceLock::new();

fn ability_en() -> &'static HashMap<String, String> {
    ABILITY_EN.get_or_init(|| parse_json(ABILITY_EN_JSON, "ability_en"))
}

/// Parse the English ability table now. Call this from a loading step so the
/// 537 KB parse never lands inside a frame — `translate_ability` would
/// otherwise do it lazily on the first ability text drawn.
pub fn warm_abilities() {
    let t0 = std::time::Instant::now();
    let n = ability_en().len();
    boot_note(&format!(
        "  ability_en warm {} keys in {}ms",
        n,
        t0.elapsed().as_millis()
    ));
}

#[cfg(feature = "3ds")]
fn boot_note(msg: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open("sdmc:/rabuka_boot.log")
    {
        let _ = writeln!(f, "{}", msg);
        let _ = f.flush();
    }
}

#[cfg(not(feature = "3ds"))]
fn boot_note(_msg: &str) {}

fn parse_json(data: &str, label: &str) -> HashMap<String, String> {
    let t0 = std::time::Instant::now();
    // Deserialize straight into the map. Going through serde_json::Value first
    // builds a full tree of enums/Vec/String for every key and then copies each
    // string again — on ARM11 that doubled both peak heap and wall time for the
    // 537 KB ability_en.json, and peak heap is what the 3DS is short of.
    match serde_json::from_str::<HashMap<String, String>>(data) {
        Ok(map) => {
            boot_note(&format!(
                "  locale {} {}B -> {} keys in {}ms",
                label,
                data.len(),
                map.len(),
                t0.elapsed().as_millis()
            ));
            map
        }
        Err(e) => {
            boot_note(&format!("  locale {} PARSE ERROR: {}", label, e));
            HashMap::new()
        }
    }
}

pub fn init() {
    let translations = Translations {
        en: parse_json(EN_JSON, "en"),
        jp: parse_json(JP_JSON, "jp"),
        names: parse_json(NAMES_JSON, "names"),
    };
    // OnceLock only sets once; subsequent calls are no-ops.
    // For language toggle, we don't need to re-init — just swap CURRENT_LANG.
    let _ = I18N.set(translations);
}

/// Translate a UI string key. Returns the value for the given language,
/// falling back to the key itself.
pub fn t(key: &str, lang: Lang) -> String {
    let Some(i18n) = I18N.get() else {
        return key.to_string();
    };
    let map = match lang {
        Lang::English => &i18n.en,
        Lang::Japanese => &i18n.jp,
    };
    map.get(key).cloned().unwrap_or_else(|| key.to_string())
}

/// Translate a UI string with simple {param} substitution.
pub fn t_fmt(key: &str, lang: Lang, params: &[(&str, &str)]) -> String {
    let mut s = t(key, lang);
    for (placeholder, value) in params {
        s = s.replace(&format!("{{{}}}", placeholder), value);
    }
    s
}

/// Translate a Japanese card name to English.
/// Returns None if no translation exists or lang is Japanese.
pub fn translate_card_name(jp_name: &str, lang: Lang) -> Option<String> {
    if lang == Lang::Japanese {
        return None;
    }
    let i18n = I18N.get()?;
    i18n.names.get(jp_name).cloned()
}

/// Get the display name for a card in the given language.
pub fn card_display_name(jp_name: &str, lang: Lang) -> String {
    match lang {
        Lang::Japanese => jp_name.to_string(),
        Lang::English => {
            translate_card_name(jp_name, Lang::English).unwrap_or_else(|| jp_name.to_string())
        }
    }
}

/// Replace JP card names embedded in engine text with their EN names
/// (English mode only; engine descriptions format JP names regardless
/// of UI language). Used by the shared text flow's println path.
pub fn translate_names_in(text: &str, lang: Lang) -> String {
    if lang == Lang::Japanese {
        return text.to_string();
    }
    let Some(i18n) = I18N.get() else {
        return text.to_string();
    };
    let mut out = text.to_string();
    // Longest keys first so a spaced variant wins over its prefix.
    let mut names: Vec<(&String, &String)> = i18n.names.iter().collect();
    names.sort_by_key(|(jp, _)| core::cmp::Reverse(jp.len()));
    for (jp, en) in names {
        if out.contains(jp.as_str()) {
            out = out.replace(jp.as_str(), en.as_str());
        }
    }
    out
}

/// Translate ability text. In English mode, looks up the full Japanese text
/// in the pre-translated table. Falls back to original (Japanese) text.
pub fn translate_ability(full_text: &str, lang: Lang) -> String {
    if lang == Lang::Japanese {
        return full_text.to_string();
    }
    if I18N.get().is_none() {
        return full_text.to_string();
    }
    ability_en()
        .get(full_text)
        .cloned()
        .unwrap_or_else(|| full_text.to_string())
}

/// Translate inline engine log markers `[[key:p=v,...]]` in a
/// rule-log line, mirroring the web UI's `translateLogMarkers`.
/// The value side is translated too (`result_*` / `zone_*` /
/// `trigger_*` keys go through `t`); a missing template keeps
/// the original marker so gaps stay visible instead of
/// rendering as empty text.
pub fn translate_log_markers(text: &str, lang: Lang) -> String {
    if !text.contains("[[") {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("[[") {
        let Some(rel_end) = rest[start..].find("]]") else {
            break;
        };
        out.push_str(&rest[..start]);
        let content = &rest[start + 2..start + rel_end];
        out.push_str(&translate_marker(content, lang));
        rest = &rest[start + rel_end + 2..];
    }
    out.push_str(rest);
    out
}

fn translate_marker(content: &str, lang: Lang) -> String {
    let sep = content
        .find(|c| c == ':' || c == ',')
        .unwrap_or(content.len());
    let key = content[..sep].trim();
    let mut params: Vec<(&str, String)> = Vec::new();
    for chunk in content[sep..].split(|c| c == ':' || c == ',') {
        let Some(eq) = chunk.find('=') else {
            continue;
        };
        let k = chunk[..eq].trim();
        if k.is_empty() {
            continue;
        }
        let mut v = chunk[eq + 1..].trim().to_string();
        if v.starts_with("result_")
            || v.starts_with("zone_")
            || v.starts_with("trigger_")
        {
            let translated = t(&v, lang);
            if translated != v {
                v = translated;
            }
        }
        params.push((k, v));
    }
    let template = t(key, lang);
    if template == key {
        return format!("[[{}]]", content);
    }
    let mut s = template;
    for (k, v) in params {
        s = s.replace(&format!("{{{}}}", k), &v);
    }
    s
}
