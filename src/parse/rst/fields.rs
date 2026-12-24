// SPDX-License-Identifier: MIT AND BSD-2-Clause
//! This module determines which fields of a field list contain prose.
//!
//! The fields of a docstring, and of the content of a directive of the Python domain, are the info fields of Sphinx.
//! `DocFieldTransformer` of `sphinx/util/docfields.py` reads the name of each field as a type and an argument.
//! `PythonDomain` in `sphinx/domains/python/__init__.py` lists the types in `doc_field_types`.
//! The first field list of a file is metadata, which `DocInfo` of docutils reads from the bibliographic fields.
//! The reader retains the names of the types and what the body of each is (`prose.md`).

use super::states::FieldMode;
use crate::parse::pytext::split_words;

/// These are the names of the fields of the Python domain whose body is a type or metadata, not prose.
/// `doc_field_types` of the Python domain names `type` and `paramtype` as the type of `param`.
/// It names `vartype` as the type of `var` and `rtype` as the type of the return value.
/// `docfields.py` hides the field `meta`.
const TYPE_FIELDS: &[&str] = &["type", "paramtype", "vartype", "rtype", "meta"];

/// These are the names of the fields of a function of the domain `c` whose body is a type.
/// `_function_doc_field_types` of `sphinx/domains/c/__init__.py` names `type` as the type of `param` and `rtype` as the
/// return type.
const C_TYPE_FIELDS: &[&str] = &["type", "rtype"];

/// These are the names of the fields of a function of the domain `js` whose body is a type.
/// `JSCallable.doc_field_types` of `sphinx/domains/javascript.py` names `paramtype` and `type` as the type of `param`
/// and `rtype` as the return type.
const JS_TYPE_FIELDS: &[&str] = &["paramtype", "type", "rtype"];

/// These are the fields of metadata whose body is prose, in the form that `fully_normalize_name` produces.
/// They are the bibliographic fields `abstract` and `dedication`, which docutils converts into topics.
const PROSE_METADATA: &[&str] = &["abstract", "dedication"];

/// Reports whether the body of the field `name` contains prose in a field list that `mode` describes.
/// `name` is the text between the colons of the field marker.
pub(super) fn is_prose(mode: FieldMode, name: &str) -> bool {
    match mode {
        FieldMode::Plain => true,
        // `DocFieldTransformer._transform_step_1` splits the name at its first whitespace into the type and the
        // argument.
        FieldMode::Info => is_prose_field(name, TYPE_FIELDS),
        FieldMode::InfoC => is_prose_field(name, C_TYPE_FIELDS),
        FieldMode::InfoJs => is_prose_field(name, JS_TYPE_FIELDS),
        // `fully_normalize_name` of `docutils/nodes.py` lower-cases a name and joins its words with one space.
        FieldMode::Metadata => PROSE_METADATA.contains(&split_words(&name.to_lowercase()).join(" ").as_str()),
    }
}

/// Reports whether the field `name` contains no type: its first word is none of `type_fields`.
fn is_prose_field(name: &str, type_fields: &[&str]) -> bool {
    split_words(name).first().is_none_or(|kind| !type_fields.contains(kind))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fields_of_the_python_domain_that_contain_a_type_are_no_prose() {
        for name in ["type x", "paramtype x", "vartype x", "rtype", "meta private"] {
            assert!(!is_prose(FieldMode::Info, name), "{name}");
        }
        for name in ["param x", "returns", "raises ValueError", "var x", "note", "typed"] {
            assert!(is_prose(FieldMode::Info, name), "{name}");
        }
        assert!(is_prose(FieldMode::Plain, "type x"));
    }

    #[test]
    fn the_first_field_list_of_a_file_contains_prose_only_in_its_abstract_and_its_dedication() {
        assert!(is_prose(FieldMode::Metadata, "Abstract"));
        assert!(is_prose(FieldMode::Metadata, "dedication"));
        assert!(!is_prose(FieldMode::Metadata, "Author"));
        assert!(!is_prose(FieldMode::Metadata, "date"));
    }
}
