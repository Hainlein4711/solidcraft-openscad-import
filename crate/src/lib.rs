#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod design_gen;
mod eval;
mod lexer;
mod parser;

#[cfg(target_arch = "wasm32")]
mod component {
    wit_bindgen::generate!({ path: "wit", world: "importer-plugin" });

    use craft::plugin::types::{FieldFailure, PluginError};
    use craft::plugin::{design, source};
    use exports::craft::plugin::importer::Guest;
    use serde_json::Value;

    use crate::design_gen::{ImportOptions, build_design};
    use crate::eval::Evaluator;
    use crate::lexer::tokenize;
    use crate::parser::parse;

    struct OpenScadImporter;

    fn invalid(field: &str, reason: impl Into<String>) -> PluginError {
        PluginError::InvalidInput(FieldFailure {
            field: field.into(),
            reason: reason.into(),
        })
    }

    impl Guest for OpenScadImporter {
        fn import_file(
            entry: String,
            file: source::FileInfo,
            options_json: String,
        ) -> Result<String, PluginError> {
            if entry != "import" {
                return Err(PluginError::Unsupported(format!(
                    "unknown importer entry '{entry}'"
                )));
            }

            let raw_opts: Value = if options_json.trim().is_empty() {
                Value::Object(Default::default())
            } else {
                serde_json::from_str(&options_json)
                    .map_err(|e| invalid("options", format!("invalid options JSON: {e}")))?
            };
            let opts = ImportOptions::from_json(&raw_opts);

            let mut bytes = Vec::with_capacity(file.size.min(8 * 1024 * 1024) as usize);
            while (bytes.len() as u64) < file.size {
                let chunk = source::read("", bytes.len() as u64, 1 << 20)?;
                if chunk.is_empty() {
                    break;
                }
                bytes.extend_from_slice(&chunk);
                if bytes.len() > 8 * 1024 * 1024 {
                    return Err(invalid("file", "OpenSCAD file exceeds 8 MiB limit"));
                }
            }

            let text = String::from_utf8(bytes)
                .map_err(|e| invalid("file", format!("OpenSCAD file is not valid UTF-8: {e}")))?;

            let tokens = tokenize(&text).map_err(|e| invalid("file", e))?;
            let ast = parse(&tokens).map_err(|e| invalid("file", e))?;

            let mut evaluator = Evaluator::new(opts.max_loop_iterations);
            let nodes = evaluator
                .eval_program(&ast)
                .map_err(|e| invalid("file", e))?;

            let (design_str, report) = build_design(
                &nodes,
                &evaluator.warnings,
                evaluator.skipped_constructs,
                &opts,
            )
            .map_err(PluginError::Unsupported)?;

            for slice in design_str.as_bytes().chunks(512 * 1024) {
                design::write(slice)?;
            }
            Ok(report.to_string())
        }
    }

    export!(OpenScadImporter);
}
