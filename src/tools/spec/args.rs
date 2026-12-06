//! A tool's arguments, declared once: an [`Args`] type declares its fields
//! in [`Args::declare`], reading each one through [`Fields::required`] or
//! [`Fields::optional`] with a [`Kind`]. That one function runs two ways:
//! walked for the schema, every field it reads is recorded (and the value
//! it builds from defaults is dropped); walked over a call's arguments, it
//! reads them. A field cannot be read without being declared; each bounded
//! kind holds its limit as a field, so no declaration can leave one out;
//! and a key the declaration does not read is refused. Optional fields of
//! which exactly one is given are declared so ([`Fields::one_of`]), the
//! schema stating it and the parse refusing any other count. A refusal
//! names the field by its path, `ops[2].name`.

use std::path::Path;

use serde_json::{Map, Value};

use super::invalid::{At, Fault, InvalidArgument};

/// A tool's arguments, or an object nested in them.
pub(crate) trait Args {
    fn declare(fields: &mut Fields<'_, '_>) -> Self;
}

/// What a field holds: its schema and how a JSON value becomes it.
pub(in crate::tools) trait Kind {
    /// A required field's kind also gives the `Default` the schema walk
    /// builds; a list's items and an optional field need none.
    type Out;

    /// The field's JSON Schema, without its description.
    fn schema(&self) -> Map<String, Value>;

    fn parse(&self, value: &Value, at: At<'_>) -> Result<Self::Out, InvalidArgument>;
}

/// The fields of one object, read in the walk that [`input_schema`] or
/// [`parse`] runs.
pub(crate) struct Fields<'w, 'a> {
    at: At<'a>,
    walk: Walk<'w, 'a>,
}

enum Walk<'w, 'a> {
    Schema(&'w mut SchemaWalk),
    Parse(&'w mut ParseWalk<'a>),
}

#[derive(Default)]
pub(super) struct SchemaWalk {
    pub(super) properties: Map<String, Value>,
    pub(super) required: Vec<Value>,
    /// Each alternative of the fields of which exactly one is given.
    pub(super) one_of: Vec<Value>,
}

impl SchemaWalk {
    /// The object schema of the fields the walk recorded, closed to any
    /// other key; without a required field it has no `required` list.
    pub(super) fn into_object_schema(self) -> Map<String, Value> {
        let mut schema = Map::new();
        schema.insert("type".into(), "object".into());
        schema.insert("properties".into(), self.properties.into());
        if !self.required.is_empty() {
            schema.insert("required".into(), self.required.into());
        }
        if !self.one_of.is_empty() {
            schema.insert("oneOf".into(), self.one_of.into());
        }
        schema.insert("additionalProperties".into(), false.into());
        schema
    }
}

/// The schema of one kind, written out key by key.
pub(super) fn schema<const N: usize>(entries: [(&str, Value); N]) -> Map<String, Value> {
    entries
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect()
}

struct ParseWalk<'a> {
    object: &'a Map<String, Value>,
    /// The code root a path is read under ([`Fields::code_root`]).
    code_root: Option<&'a Path>,
    declared: Vec<&'static str>,
    /// The first fault, in declaration order; the walk reads no further.
    fault: Option<InvalidArgument>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Presence {
    Required,
    Optional,
}

impl<'a> Fields<'_, 'a> {
    /// The code root an absolute path among the arguments is read under:
    /// `None` in the walk for the schema, and in an object the arguments
    /// nest, where no path is read.
    pub(in crate::tools) fn code_root(&self) -> Option<&'a Path> {
        match &self.walk {
            Walk::Schema(_) => None,
            Walk::Parse(walk) => walk.code_root,
        }
    }

    pub(in crate::tools) fn required<K: Kind<Out: Default>>(
        &mut self,
        name: &'static str,
        description: &'static str,
        kind: &K,
    ) -> K::Out {
        self.field(name, description, kind, Presence::Required)
            .unwrap_or_default()
    }

    pub(in crate::tools) fn optional<K: Kind>(
        &mut self,
        name: &'static str,
        description: &'static str,
        kind: &K,
    ) -> Option<K::Out> {
        self.field(name, description, kind, Presence::Optional)
    }

    /// Exactly one of `names`, fields declared optional, is given: the
    /// schema states it, and the parse refuses the object, at its own path,
    /// with none of them or several.
    pub(in crate::tools) fn one_of(&mut self, names: &'static [&'static str]) {
        match &mut self.walk {
            Walk::Schema(walk) => {
                let each = names.iter().map(|&name| {
                    let mut required = Map::new();
                    required.insert("required".into(), Value::Array(vec![name.into()]));
                    Value::Object(required)
                });
                walk.one_of = each.collect();
            }
            Walk::Parse(walk) => {
                let given = names.iter().filter(|&&name| walk.object.contains_key(name));
                if walk.fault.is_none() && given.count() != 1 {
                    let fault = Fault::NotOneKeyOf(names.to_vec());
                    walk.fault = Some(InvalidArgument::new(self.at, fault));
                }
            }
        }
    }

    fn field<K: Kind>(
        &mut self,
        name: &'static str,
        description: &'static str,
        kind: &K,
        presence: Presence,
    ) -> Option<K::Out> {
        let at = At::Field(&self.at, name);
        match &mut self.walk {
            Walk::Schema(walk) => {
                let mut schema = kind.schema();
                schema.insert("description".into(), description.into());
                walk.properties.insert(name.into(), schema.into());
                if presence == Presence::Required {
                    walk.required.push(name.into());
                }
                None
            }
            Walk::Parse(walk) => {
                walk.declared.push(name);
                if walk.fault.is_some() {
                    return None;
                }
                let parsed = match walk.object.get(name) {
                    Some(value) => kind.parse(value, at).map(Some),
                    None if presence == Presence::Optional => Ok(None),
                    None => Err(InvalidArgument::new(at, Fault::Missing)),
                };
                parsed.unwrap_or_else(|fault| {
                    walk.fault = Some(fault);
                    None
                })
            }
        }
    }
}

/// The JSON Schema of `A`: an object of its declared fields, closed to any
/// other key.
pub(crate) fn input_schema<A: Args>() -> Map<String, Value> {
    declared_schema(A::declare, None)
}

/// The object schema of the fields `declare` reads, closed to any other
/// key. `tag` (a union's) leads the properties `required` lists.
pub(super) fn declared_schema<T>(
    declare: impl FnOnce(&mut Fields<'_, '_>) -> T,
    tag: Option<(&'static str, Value)>,
) -> Map<String, Value> {
    let mut walk = SchemaWalk::default();
    declare(&mut Fields {
        at: At::Root,
        walk: Walk::Schema(&mut walk),
    });
    if let Some((name, schema)) = tag {
        walk.properties.insert(name.into(), schema);
        walk.required.insert(0, name.into());
    }
    walk.into_object_schema()
}

/// `object` read as `A`, refused at its first fault in declaration order,
/// then at its first undeclared key in key order.
pub(in crate::tools) fn parse<A: Args>(
    object: &Map<String, Value>,
    at: At<'_>,
) -> Result<A, InvalidArgument> {
    read_fields(object, at, &[], None, A::declare)
}

/// A call's arguments `object` read as `A`, as [`parse`] reads them, an
/// absolute path among them read under `code_root`.
pub(super) fn parse_under<A: Args>(
    object: &Map<String, Value>,
    code_root: &Path,
) -> Result<A, InvalidArgument> {
    read_fields(object, At::Root, &[], Some(code_root), A::declare)
}

/// `object` read by `declare`, with `skip` (a union's tag) taken as read.
pub(super) fn read_fields<T>(
    object: &Map<String, Value>,
    at: At<'_>,
    skip: &[&'static str],
    code_root: Option<&Path>,
    declare: impl FnOnce(&mut Fields<'_, '_>) -> T,
) -> Result<T, InvalidArgument> {
    let mut walk = ParseWalk {
        object,
        code_root,
        // clone: the walk adds each field it declares to the names it skips.
        declared: skip.to_vec(),
        fault: None,
    };
    let value = declare(&mut Fields {
        at,
        walk: Walk::Parse(&mut walk),
    });
    if let Some(fault) = walk.fault {
        return Err(fault);
    }
    match object
        .keys()
        .find(|key| !walk.declared.contains(&key.as_str()))
    {
        Some(key) => Err(InvalidArgument::new(At::Field(&at, key), Fault::Unknown)),
        None => Ok(value),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_spec_without_required_fields_has_no_required_list() {
        #[derive(Debug)]
        struct Empty;
        impl Args for Empty {
            fn declare(_: &mut Fields<'_, '_>) -> Self {
                Self
            }
        }
        assert_eq!(
            Value::Object(input_schema::<Empty>()),
            json!({ "type": "object", "properties": {}, "additionalProperties": false })
        );
        let refused = parse::<Empty>(json!({ "x": 1 }).as_object().unwrap(), At::Root);
        assert_eq!(refused.unwrap_err().field.unwrap().to_string(), "x");
    }

    /// One of two optional fields: the schema's `oneOf`, and a parse that
    /// takes either and refuses both or neither at the object's path.
    #[test]
    fn exactly_one_of_two_fields_is_stated_and_read() {
        #[derive(Debug, PartialEq, Eq)]
        struct Either {
            a: Option<bool>,
            b: Option<bool>,
        }
        impl Args for Either {
            fn declare(fields: &mut Fields<'_, '_>) -> Self {
                let a = fields.optional("a", "A.", &crate::tools::spec::kinds::Bool);
                let b = fields.optional("b", "B.", &crate::tools::spec::kinds::Bool);
                fields.one_of(&["a", "b"]);
                Self { a, b }
            }
        }
        let schema = Value::Object(input_schema::<Either>());
        assert_eq!(
            schema["oneOf"],
            json!([{ "required": ["a"] }, { "required": ["b"] }])
        );
        let at = At::Field(&At::Root, "proof");
        let read = |value: Value| parse::<Either>(value.as_object().unwrap(), at);

        let one = read(json!({ "b": true })).unwrap();

        assert_eq!(
            one,
            Either {
                a: None,
                b: Some(true)
            }
        );
        for refused in [json!({}), json!({ "a": true, "b": false })] {
            let fault = read(refused).unwrap_err();
            assert_eq!(fault.field.unwrap().to_string(), "proof");
            assert_eq!(fault.fault, Fault::NotOneKeyOf(vec!["a", "b"]));
        }
    }
}
