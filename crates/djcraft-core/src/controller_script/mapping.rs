#![forbid(unsafe_code)]
//! Reads a Mixxx controller mapping (`*.midi.xml`): its script files, its input bindings and
//! its LED outputs.

use std::path::{Path, PathBuf};

use crate::DjError;

/// A JavaScript file the mapping needs, with the name of the object that holds its functions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptFile {
    pub filename: String,
    pub prefix: String,
}

/// How the MIDI value of a plain binding is turned into a control value.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InputOptions {
    /// The key names a script function instead of a control.
    pub script: bool,
    pub invert: bool,
    pub button: bool,
    pub switch: bool,
    /// Relative encoder, two's complement around 0.
    pub diff: bool,
    pub select_knob: bool,
    /// Relative encoder around 64.
    pub rot64: bool,
    pub rot64_inv: bool,
    pub rot64_fast: bool,
    pub spread64: bool,
    pub herc_jog: bool,
    pub herc_jog_fast: bool,
    pub fourteen_bit_msb: bool,
    pub fourteen_bit_lsb: bool,
}

/// One incoming MIDI message bound to a control or a script function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputBinding {
    pub status: u8,
    pub midino: u8,
    pub group: String,
    /// A control name, or with `options.script` an expression that gives a function.
    pub key: String,
    pub options: InputOptions,
}

/// One LED: sends `on` while the control value is inside `minimum..=maximum`, else `off`.
#[derive(Debug, Clone, PartialEq)]
pub struct OutputBinding {
    pub group: String,
    pub key: String,
    pub status: u8,
    pub midino: u8,
    pub on: u8,
    pub off: u8,
    pub minimum: f64,
    pub maximum: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScriptMapping {
    pub name: String,
    pub author: String,
    pub scripts: Vec<ScriptFile>,
    pub inputs: Vec<InputBinding>,
    pub outputs: Vec<OutputBinding>,
    /// The mapping's own settings with their default values, each as a JSON value.
    pub settings: Vec<(String, String)>,
    /// Folder of the mapping file; its scripts are looked for here first.
    pub folder: PathBuf,
}

fn without_comments(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        match rest[start..].find("-->") {
            Some(end) => rest = &rest[start + end + 3..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// The text of the first `<tag>...</tag>` in `block`.
fn tag_text(block: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let start = block.find(&open)? + open.len();
    let end = block[start..].find(&format!("</{tag}>"))?;
    Some(unescape(block[start..start + end].trim()))
}

/// Every `<tag>...</tag>` body in `xml`, in order.
fn blocks<'a>(xml: &'a str, tag: &str) -> Vec<&'a str> {
    let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
    let mut found = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find(&open) {
        let body = &rest[start + open.len()..];
        let Some(end) = body.find(&close) else {
            break;
        };
        found.push(&body[..end]);
        rest = &body[end + close.len()..];
    }
    found
}

/// The value of `name="..."` inside one tag.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let mut search = 0;
    while let Some(at) = tag[search..].find(name) {
        let start = search + at;
        search = start + name.len();
        let boundary = tag[..start]
            .chars()
            .next_back()
            .is_none_or(char::is_whitespace);
        let rest = tag[search..].trim_start();
        if !boundary || !rest.starts_with('=') {
            continue;
        }
        let rest = rest[1..].trim_start();
        let quote = rest.chars().next().filter(|c| *c == '"' || *c == '\'')?;
        let end = rest[1..].find(quote)?;
        return Some(unescape(&rest[1..1 + end]));
    }
    None
}

/// `0x91`, `0X91` or `145`.
fn number(text: &str) -> Option<u8> {
    let text = text.trim();
    match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        Some(hex) => u8::from_str_radix(hex, 16).ok(),
        None => text.parse().ok(),
    }
}

fn options(block: &str) -> InputOptions {
    let mut out = InputOptions::default();
    let Some(body) = blocks(block, "options").first().copied() else {
        return out;
    };
    for part in body.split('<').skip(1) {
        let name: String = part
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect::<String>()
            .to_ascii_lowercase();
        match name.as_str() {
            "script-binding" => out.script = true,
            "invert" => out.invert = true,
            "button" => out.button = true,
            "switch" => out.switch = true,
            "diff" => out.diff = true,
            "selectknob" => out.select_knob = true,
            "rot64" => out.rot64 = true,
            "rot64inv" => out.rot64_inv = true,
            "rot64fast" => out.rot64_fast = true,
            "spread64" => out.spread64 = true,
            "hercjog" => out.herc_jog = true,
            "hercjogfast" => out.herc_jog_fast = true,
            "fourteen-bit-msb" => out.fourteen_bit_msb = true,
            "fourteen-bit-lsb" => out.fourteen_bit_lsb = true,
            _ => {}
        }
    }
    out
}

/// Parses the text of a mapping file. Bindings that lack a status or a number are skipped.
pub fn parse_mapping(xml: &str) -> ScriptMapping {
    let xml = without_comments(xml);
    let mut mapping = ScriptMapping {
        name: tag_text(&xml, "name").unwrap_or_default(),
        author: tag_text(&xml, "author").unwrap_or_default(),
        ..ScriptMapping::default()
    };
    if let Some(files) = blocks(&xml, "scriptfiles").first() {
        for tag in files.split("<file").skip(1) {
            let tag = tag.split('>').next().unwrap_or("");
            if let Some(filename) = attribute(tag, "filename") {
                mapping.scripts.push(ScriptFile {
                    filename,
                    prefix: attribute(tag, "functionprefix").unwrap_or_default(),
                });
            }
        }
    }
    for option in xml.split("<option").skip(1) {
        let tag = option.split('>').next().unwrap_or("");
        let body = option.split("</option>").next().unwrap_or("");
        let Some(variable) = attribute(tag, "variable") else {
            continue;
        };
        let default = attribute(tag, "default").unwrap_or_default();
        let value = match attribute(tag, "type").unwrap_or_default().as_str() {
            "boolean" => (default == "true").to_string(),
            "integer" | "real" => default
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .map_or_else(|| "0".to_string(), |n| n.to_string()),
            "enum" => {
                let values: Vec<&str> = body.split("<value").skip(1).collect();
                let chosen = values
                    .iter()
                    .find(|v| {
                        attribute(v.split('>').next().unwrap_or(""), "default").as_deref()
                            == Some("true")
                    })
                    .or(values.first());
                let text = chosen
                    .and_then(|v| v.split_once('>'))
                    .map(|(_, rest)| rest.split('<').next().unwrap_or("").trim())
                    .unwrap_or("");
                serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_string())
            }
            _ => continue,
        };
        mapping.settings.push((variable, value));
    }
    for block in blocks(&xml, "control") {
        let (Some(status), Some(midino), Some(key)) = (
            tag_text(block, "status").and_then(|t| number(&t)),
            tag_text(block, "midino").and_then(|t| number(&t)),
            tag_text(block, "key"),
        ) else {
            continue;
        };
        mapping.inputs.push(InputBinding {
            status,
            midino,
            group: tag_text(block, "group").unwrap_or_default(),
            key,
            options: options(block),
        });
    }
    for block in blocks(&xml, "output") {
        let (Some(status), Some(midino), Some(key)) = (
            tag_text(block, "status").and_then(|t| number(&t)),
            tag_text(block, "midino").and_then(|t| number(&t)),
            tag_text(block, "key"),
        ) else {
            continue;
        };
        let byte = |tag: &str, default: u8| {
            tag_text(block, tag)
                .and_then(|t| number(&t))
                .unwrap_or(default)
        };
        let real = |tag: &str, default: f64| {
            tag_text(block, tag)
                .and_then(|t| t.parse().ok())
                .unwrap_or(default)
        };
        mapping.outputs.push(OutputBinding {
            group: tag_text(block, "group").unwrap_or_default(),
            key,
            status,
            midino,
            on: byte("on", 0x7f),
            off: byte("off", 0x00),
            // Mixxx's defaults: the whole 0..=1 range counts as "on".
            minimum: real("minimum", 0.0),
            maximum: real("maximum", 1.0),
        });
    }
    mapping
}

/// Reads a mapping file from disk.
pub fn read_mapping(path: &Path) -> Result<ScriptMapping, DjError> {
    let bytes = std::fs::read(path)
        .map_err(|e| DjError::Deck(format!("Cannot read mapping {}: {e}", path.display())))?;
    let mut mapping = parse_mapping(&String::from_utf8_lossy(&bytes));
    if mapping.inputs.is_empty() && mapping.outputs.is_empty() && mapping.scripts.is_empty() {
        return Err(DjError::Deck(format!(
            "{} is not a Mixxx controller mapping",
            path.display()
        )));
    }
    mapping.folder = path.parent().map(Path::to_path_buf).unwrap_or_default();
    Ok(mapping)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<MixxxControllerPreset mixxxVersion="2.4" schemaVersion="1">
  <info><name>Test Deck &amp; Mixer</name><author>Someone</author></info>
  <controller id="Test">
    <scriptfiles>
      <file functionprefix="" filename="lodash.mixxx.js"/>
      <file filename="Test-scripts.js" functionprefix="TestDeck"/>
    </scriptfiles>
    <controls>
      <!-- <control><status>0x90</status><midino>0x01</midino><key>ghost</key></control> -->
      <control>
        <group>[Channel1]</group>
        <key>play</key>
        <status>0x90</status>
        <midino>0x0B</midino>
        <options><Normal/></options>
      </control>
      <control>
        <group>[Channel2]</group>
        <key>TestDeck.wheelTurn</key>
        <status>177</status>
        <midino>33</midino>
        <options>
          <Script-Binding/>
        </options>
      </control>
      <control>
        <group>[Master]</group><key>crossfader</key>
        <status>0xB0</status><midino>0x08</midino>
        <options><invert/><soft-takeover/></options>
      </control>
      <control><group>[Channel1]</group><key>broken</key><status>zz</status></control>
    </controls>
    <outputs>
      <output>
        <group>[Channel1]</group><key>play_indicator</key>
        <status>0x90</status><midino>0x0B</midino>
        <on>0x7F</on><off>0x01</off><minimum>0.5</minimum>
      </output>
      <output>
        <group>[Channel1]</group><key>cue_indicator</key>
        <status>0x90</status><midino>0x0C</midino>
      </output>
    </outputs>
  </controller>
</MixxxControllerPreset>"#;

    #[test]
    fn reads_scripts_inputs_and_outputs() {
        let mapping = parse_mapping(SAMPLE);
        assert_eq!(mapping.name, "Test Deck & Mixer");
        assert_eq!(mapping.author, "Someone");
        assert_eq!(
            mapping.scripts,
            vec![
                ScriptFile {
                    filename: "lodash.mixxx.js".into(),
                    prefix: String::new()
                },
                ScriptFile {
                    filename: "Test-scripts.js".into(),
                    prefix: "TestDeck".into()
                },
            ]
        );
        assert_eq!(
            mapping.inputs.len(),
            3,
            "the commented and the broken one are out"
        );
        let play = &mapping.inputs[0];
        assert_eq!((play.status, play.midino), (0x90, 0x0b));
        assert_eq!(
            (play.group.as_str(), play.key.as_str()),
            ("[Channel1]", "play")
        );
        assert_eq!(play.options, InputOptions::default());
        let wheel = &mapping.inputs[1];
        assert_eq!((wheel.status, wheel.midino), (0xb1, 33));
        assert!(wheel.options.script);
        assert!(mapping.inputs[2].options.invert);

        assert_eq!(mapping.outputs.len(), 2);
        let led = &mapping.outputs[0];
        assert_eq!(
            (led.on, led.off, led.minimum, led.maximum),
            (0x7f, 1, 0.5, 1.0)
        );
        let plain = &mapping.outputs[1];
        assert_eq!((plain.on, plain.off, plain.minimum), (0x7f, 0, 0.0));
    }

    #[test]
    fn attributes_match_whole_names_only() {
        let tag = r#" myfilename="no" filename = 'yes.js' functionprefix="P""#;
        assert_eq!(attribute(tag, "filename").as_deref(), Some("yes.js"));
        assert_eq!(attribute(tag, "functionprefix").as_deref(), Some("P"));
        assert_eq!(attribute(tag, "missing"), None);
        assert_eq!(number("0X1f"), Some(31));
        assert_eq!(number(" 7 "), Some(7));
        assert_eq!(number("300"), None);
    }

    #[test]
    fn a_file_that_is_no_mapping_is_refused() {
        let dir = std::env::temp_dir().join(format!("djcraft-mapping-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("notes.xml");
        std::fs::write(&path, "<notes><note>hello</note></notes>").expect("write");
        assert!(read_mapping(&path).is_err());
        std::fs::write(&path, SAMPLE).expect("write");
        let mapping = read_mapping(&path).expect("read");
        assert_eq!(mapping.folder, dir);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_carry_their_default_values() {
        let mapping = parse_mapping(
            r#"<MixxxControllerPreset><settings>
            <option variable="soft" type="boolean" default="true" label="S"/>
            <option variable="delay" type="integer" min="0" default="100" label="D"><description>x</description></option>
            <option variable="layout" type="enum" label="L">
              <value label="A">first</value><value label="B" default="true">second</value>
            </option>
            <option variable="plain" type="enum"><value>only</value></option>
            </settings><controller><controls></controls></controller></MixxxControllerPreset>"#,
        );
        let expected = [
            ("soft", "true"),
            ("delay", "100"),
            ("layout", "\"second\""),
            ("plain", "\"only\""),
        ];
        let got: Vec<(&str, &str)> = mapping
            .settings
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        assert_eq!(got, expected);
    }
}
