// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use crate::api::SPECIFICATION;
use serde_json::Value;

const MAX_DEPTH: usize = 3;

pub struct Operation {
    pub address: &'static str,
    pub parameters: Vec<Field>,
    pub answer: Vec<Field>,
    pub results: Vec<Field>,
}

pub struct Field {
    pub name: String,
    pub kind: String,
    pub is_required: bool,
    pub description: String,
    pub choices: Vec<String>,
    pub default: String,
}

/// The operations of the specification with these ids, in this order.
pub fn operations(ids: &str) -> Vec<Operation> {
    ids.split(' ').map(operation).collect()
}

fn operation(id: &str) -> Operation {
    let paths = SPECIFICATION["paths"].as_object().expect("paths are an object");
    let found = paths.iter().find(|(_, path)| path["get"]["operationId"] == id);
    let (address, path) = found.expect("the operation exists");
    let operation = &path["get"];
    let parameters = operation["parameters"].as_array().into_iter().flatten();
    let content = &operation["responses"]["200"]["content"]["application/json"];
    let mut answer = Vec::new();
    let mut results = Vec::new();
    for (name, schema, is_required) in properties(&content["schema"]) {
        answer.push(field(name.to_string(), schema, is_required));
        let own = if name == "results" { &mut results } else { &mut answer };
        let prefix = if name == "results" { "" } else { name };
        add_inner(own, prefix, schema, 1);
    }
    Operation {
        address,
        parameters: parameters.map(parameter_field).collect(),
        answer,
        results,
    }
}

fn parameter_field(parameter: &'static Value) -> Field {
    let parameter = resolved(parameter);
    let name = text(&parameter["name"]);
    let is_required = parameter["required"] == true;
    let description = text(&parameter["description"]);
    Field { description, ..field(name, &parameter["schema"], is_required) }
}

fn field(name: String, schema: &'static Value, is_required: bool) -> Field {
    let resolved = resolved(schema);
    let described = [schema, resolved].into_iter().map(|part| text(&part["description"]));
    let choices = resolved["enum"].as_array().into_iter().flatten();
    Field {
        name,
        kind: kind(schema),
        is_required,
        description: described
            .into_iter()
            .find(|text| !text.is_empty())
            .unwrap_or_default(),
        choices: choices.map(text).collect(),
        default: text(&resolved["default"]),
    }
}

fn add_inner(
    fields: &mut Vec<Field>,
    prefix: &str,
    schema: &'static Value,
    depth: usize,
) {
    let schema = resolved(schema);
    let schema = if schema["items"].is_object() { &schema["items"] } else { schema };
    for (name, schema, is_required) in properties(schema) {
        let name = [prefix, name].into_iter().filter(|part| !part.is_empty());
        let name = name.collect::<Vec<_>>().join(".");
        fields.push(field(name.clone(), schema, is_required));
        if depth < MAX_DEPTH {
            add_inner(fields, &name, schema, depth + 1);
        }
    }
}

/// Names, schemas and whether they are always there, later parts of `allOf` first.
fn properties(schema: &'static Value) -> Vec<(&'static str, &'static Value, bool)> {
    let schema = resolved(schema);
    let mut found: Vec<(&str, &Value, bool)> = Vec::new();
    for part in schema["allOf"].as_array().into_iter().flatten() {
        for property in properties(part) {
            match found.iter_mut().find(|(name, ..)| *name == property.0) {
                Some(known) => *known = property,
                None => found.push(property),
            }
        }
    }
    let required = schema["required"].as_array();
    let own = schema["properties"].as_object().into_iter().flatten();
    let own = own.filter(|(_, schema)| schema["deprecated"] != true);
    found.extend(own.map(|(name, schema)| {
        let is_required =
            required.is_some_and(|names| names.iter().any(|own| own == name));
        (name.as_str(), schema, is_required)
    }));
    found
}

fn resolved(schema: &'static Value) -> &'static Value {
    let Some(reference) = schema["$ref"].as_str() else { return schema };
    let found = SPECIFICATION.pointer(reference.trim_start_matches('#'));
    found.expect("references lead somewhere")
}

fn kind(schema: &'static Value) -> String {
    let schema = resolved(schema);
    if schema["items"].is_object() {
        return format!("{}[]", kind(&schema["items"]));
    }
    let first = &schema["enum"][0];
    match schema["type"].as_str() {
        Some(kind) => kind.to_string(),
        None if first.is_number() => "integer".to_string(),
        None if first.is_string() => "string".to_string(),
        None => "object".to_string(),
    }
}

fn text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        value => value.to_string(),
    }
}

impl Field {
    /// The parts of the description, and whether each is code.
    pub fn parts(&self) -> impl Iterator<Item = (&str, bool)> {
        let parts = self.description.split('`').enumerate();
        parts.map(|(place, part)| (part, place % 2 == 1))
    }
}
