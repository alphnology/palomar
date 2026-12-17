//! Structural Graph field selection: commas inside modifier arguments are not separators.
//! Resource adapters still decide which fields and modifiers they implement; parsing an
//! analytics expression never implies that its metrics exist.

use crate::engine::EngineError;

const INVALID: &str = "Malformed Graph fields expression.";

/// Preserve each complete expression, including modifiers and their raw arguments.
/// Empty entries are preserved so each adapter keeps its existing empty-field policy.
pub(super) fn split(input: &str) -> Result<Vec<&str>, EngineError> {
    let bytes = input.as_bytes();
    let mut position = 0;
    let mut fields = Vec::new();
    loop {
        whitespace(bytes, &mut position);
        let start = position;
        if position < bytes.len() && bytes[position] != b',' {
            identifier(bytes, &mut position)?;
            whitespace(bytes, &mut position);
            while bytes.get(position) == Some(&b'.') {
                position += 1;
                identifier(bytes, &mut position)?;
                whitespace(bytes, &mut position);
                if bytes.get(position) != Some(&b'(') {
                    return Err(EngineError::Parameter(INVALID));
                }
                position = group_end(bytes, position)?;
                whitespace(bytes, &mut position);
            }
        }
        fields.push(input[start..position].trim());
        if position == bytes.len() {
            return Ok(fields);
        }
        if bytes[position] != b',' {
            return Err(EngineError::Parameter(INVALID));
        }
        position += 1;
    }
}

fn whitespace(bytes: &[u8], position: &mut usize) {
    while bytes.get(*position).is_some_and(u8::is_ascii_whitespace) {
        *position += 1;
    }
}

fn identifier(bytes: &[u8], position: &mut usize) -> Result<(), EngineError> {
    if !bytes
        .get(*position)
        .is_some_and(|byte| byte.is_ascii_alphabetic() || *byte == b'_')
    {
        return Err(EngineError::Parameter(INVALID));
    }
    *position += 1;
    while bytes
        .get(*position)
        .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
    {
        *position += 1;
    }
    Ok(())
}

fn group_end(bytes: &[u8], start: usize) -> Result<usize, EngineError> {
    let mut closers = vec![b')'];
    let mut quote = None;
    let mut escaped = false;
    for (position, &byte) in bytes.iter().enumerate().skip(start + 1) {
        if let Some(delimiter) = quote {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == delimiter {
                quote = None;
            }
            continue;
        }
        match byte {
            b'"' | b'\'' => quote = Some(byte),
            b'(' => closers.push(b')'),
            b'[' => closers.push(b']'),
            b'{' => closers.push(b'}'),
            b')' | b']' | b'}' => {
                if closers.pop() != Some(byte) {
                    return Err(EngineError::Parameter(INVALID));
                }
                if closers.is_empty() {
                    return Ok(position + 1);
                }
            }
            _ => {}
        }
    }
    Err(EngineError::Parameter(INVALID))
}

#[cfg(test)]
mod tests {
    use super::split;

    #[test]
    fn modifiers_arrays_and_quoted_delimiters_stay_with_their_field() {
        let expression =
            r#"analytics.start(1).country_codes(["US","IN"]).filter({"label":"a,)雪"})"#;
        assert_eq!(
            split(&format!("id, {expression}, name")).unwrap(),
            ["id", expression, "name"]
        );
        assert_eq!(
            split("id,preview.invalidate(true),qr_image_url.format(PNG)").unwrap(),
            ["id", "preview.invalidate(true)", "qr_image_url.format(PNG)"]
        );
        assert_eq!(
            split(r#"a.f("escaped\"),comma",'x\\y'),b"#).unwrap(),
            [r#"a.f("escaped\"),comma",'x\\y')"#, "b"]
        );
        assert_eq!(
            split("a.f(nested(1,2)), b").unwrap(),
            ["a.f(nested(1,2))", "b"]
        );
        assert_eq!(split("id,,name,").unwrap(), ["id", "", "name", ""]);
        assert_eq!(split(" ").unwrap(), [""]);
    }

    #[test]
    fn malformed_structure_fails_instead_of_returning_partial_fields() {
        for input in [
            "id,analytics.start(1",
            "id,a.f([1,2))",
            "a.f(1)]",
            "a.f('x)",
            "a.f(\"x\\\")",
            "a.f(1)junk",
            "a.f",
            "a..f(1)",
            "a(1)",
            "a{name}",
            "a.f(1)).g(2)",
        ] {
            assert!(split(input).is_err(), "{input}");
        }
    }
}
