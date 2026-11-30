//! Publish the import route's single-document schema with its local definitions.

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::{Map, Value, json};

const REQUEST_SCHEMA: &str =
    "/paths/~1api~1v1~1jobs/post/requestBody/content/application~1json/schema";
const COMPONENT: &str = "#/components/schemas/";
const PATH: &str = "schemas/jobs/job.v1.json";

fn component(reference: &str) -> Result<&str, String> {
    reference
        .strip_prefix(COMPONENT)
        .filter(|name| !name.is_empty() && !name.contains(['/', '~', '#', '%']))
        .ok_or_else(|| format!("expected a local schema component, got {reference}"))
}

fn rewrite(schema: &mut Value, pending: &mut BTreeSet<String>) -> Result<(), String> {
    match schema {
        Value::Object(map) => {
            if let Some(reference) = map.get_mut("$ref") {
                let name = component(reference.as_str().ok_or("invalid schema reference")?)?;
                pending.insert(name.to_owned());
                *reference = Value::String(format!("#/$defs/{name}"));
            }
            for (key, value) in map {
                match key.as_str() {
                    "properties" | "patternProperties" | "dependentSchemas" | "$defs" => {
                        for subschema in value
                            .as_object_mut()
                            .ok_or("invalid schema map")?
                            .values_mut()
                        {
                            rewrite(subschema, pending)?;
                        }
                    }
                    // These hold instance data, not schemas.
                    "example" | "examples" | "default" | "const" | "enum" => {}
                    _ => rewrite(value, pending)?,
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                rewrite(item, pending)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn generate(api: &Value) -> Result<Value, String> {
    let components = api
        .pointer("/components/schemas")
        .ok_or("missing schemas")?;
    let request = api
        .pointer(REQUEST_SCHEMA)
        .ok_or("missing import request schema")?;
    let request = match request.get("$ref") {
        Some(reference) => components
            .get(component(
                reference
                    .as_str()
                    .ok_or("invalid import request reference")?,
            )?)
            .ok_or("unresolved import request reference")?,
        None => request,
    };
    let mut item = request
        .pointer("/properties/documents/items")
        .and_then(Value::as_object)
        .cloned()
        .ok_or("missing import document item schema")
        .map(Value::Object)?;
    let mut pending = BTreeSet::new();
    rewrite(&mut item, &mut pending)?;
    let mut definitions = Map::new();
    while let Some(name) = pending.pop_first() {
        if definitions.contains_key(&name) {
            continue;
        }
        let mut definition = components
            .get(&name)
            .ok_or_else(|| format!("missing component {name}"))?
            .clone();
        rewrite(&mut definition, &mut pending)?;
        definitions.insert(name, definition);
    }
    item["$schema"] = json!("https://json-schema.org/draft/2020-12/schema");
    item["$id"] = json!("https://fieldlink.dev/schemas/jobs/job.v1.json");
    item["$defs"] = Value::Object(definitions);
    Ok(item)
}

pub fn run(root: &Path, check: bool) -> Result<String, Vec<String>> {
    let api = std::fs::read(root.join("services/fieldlinkd/openapi.json"))
        .map_err(|error| vec![error.to_string()])?;
    let api = serde_json::from_slice(&api).map_err(|error| vec![error.to_string()])?;
    let schema = generate(&api).map_err(|error| vec![error])?;
    let mut bytes = serde_json::to_vec_pretty(&schema).map_err(|error| vec![error.to_string()])?;
    bytes.push(b'\n');
    let path = root.join(PATH);
    if check {
        if std::fs::read(&path).ok().as_deref() != Some(&bytes) {
            return Err(vec![format!(
                "{PATH} differs from the import route; run `just openapi`"
            )]);
        }
    } else {
        std::fs::create_dir_all(root.join("schemas/jobs"))
            .and_then(|()| std::fs::write(path, bytes))
            .map_err(|error| vec![error.to_string()])?;
    }
    Ok(format!("{PATH} matches the import route"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn api() -> Value {
        serde_json::from_slice(include_bytes!("../../services/fieldlinkd/openapi.json")).unwrap()
    }

    #[test]
    fn export_follows_only_the_import_item_and_its_local_references() {
        let mut api = api();
        api["components"]["schemas"]["Register"]["properties"]["unit"]["$ref"] =
            json!("#/components/schemas/X");
        api["components"]["schemas"]["X"] = json!({"$ref": "#/components/schemas/Register"});
        let schema = generate(&api).unwrap();
        assert_eq!(schema["$ref"], "#/$defs/JobDocument");
        assert_eq!(schema["$defs"]["X"]["$ref"], "#/$defs/Register");
        assert!(schema["$defs"].get("JobsRequest").is_none());
        assert!(schema["$defs"].get("Unit").is_none());
        for invalid in [
            "#/components/schemas/Absent",
            "https://example.org/schema.json",
        ] {
            api["components"]["schemas"]["X"]["$ref"] = json!(invalid);
            assert!(generate(&api).is_err());
        }
    }

    #[test]
    fn standalone_contract_distinguishes_structure_from_catalogue_policy() {
        let api = api();
        let schema = generate(&api).unwrap();
        let validator = jsonschema::validator_for(&schema).unwrap();
        let catalogue = super::super::repo_root().join("catalog/example-field-work");
        let files = [
            "catalog.toml",
            "jobs/zaehlerwechsel.toml",
            "jobs/telco-repair.toml",
        ]
        .map(|path| fieldlink_core::SourceFile {
            path: path.to_owned(),
            text: std::fs::read_to_string(catalogue.join(path)).unwrap(),
        });
        let catalogue = fieldlink_core::compile(&files).unwrap();
        let admissible = |value: &Value| {
            fieldlink_core::job::validate(
                &catalogue,
                &fieldlink_core::JobDocument::from_value(value.clone()),
                fieldlink_core::Date::parse("2026-11-24").unwrap(),
            )
            .is_ok()
        };
        let mut meter = api["components"]["schemas"]["JobDocument"]["example"].clone();
        meter["site"]["addition"] = Value::Null;
        meter["facts"] = Value::Null;
        meter["not_before"] = Value::Null;
        assert!(validator.is_valid(&meter));
        assert!(admissible(&meter));
        assert!(!validator.is_valid(&json!({"documents": [meter]})));
        meter["registers"][0]["unexpected"] = json!(true);
        assert!(!validator.is_valid(&meter));
        assert!(!admissible(&meter));

        let repair: Value = serde_json::from_slice(include_bytes!(
            "../../examples/field-work/telco-repair.json"
        ))
        .unwrap();
        assert!(validator.is_valid(&repair));
        assert!(admissible(&repair));
        let mut invalid = repair.clone();
        invalid["assets"] = json!("not-an-array");
        assert!(!validator.is_valid(&invalid));
        invalid = repair.clone();
        invalid["extra"] = Value::Null;
        assert!(!validator.is_valid(&invalid));
        // The same structural schema serves a site-only repair. Requiring a
        // customer for a meter exchange is a separate catalogue decision.
        let mut other_type = repair;
        other_type["type"] = json!("zaehlerwechsel");
        assert!(validator.is_valid(&other_type));
        assert!(!admissible(&other_type));
    }
}
