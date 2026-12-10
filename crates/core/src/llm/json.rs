use crate::llm::LlmError;
use serde::de::DeserializeOwned;

/// Parse JSON from a potentially noisy LLM response:
/// - strips optional markdown code fences (```json ... ```)
/// - slices from the first `{` to the last `}`
/// - deserializes via `serde_json::from_str`
pub fn parse_json<T: DeserializeOwned>(raw: &str) -> Result<T, LlmError> {
    let trimmed = raw.trim();
    let without_fences = strip_code_fences(trimmed);
    let start = without_fences
        .find('{')
        .ok_or_else(|| LlmError::BadResponse("no JSON object opening '{' found".to_string()))?;
    let end = without_fences
        .rfind('}')
        .ok_or_else(|| LlmError::BadResponse("no JSON object closing '}' found".to_string()))?;
    if end < start {
        return Err(LlmError::BadResponse(
            "invalid JSON brace order".to_string(),
        ));
    }
    let slice = &without_fences[start..=end];
    serde_json::from_str(slice).map_err(|e| LlmError::BadResponse(format!("JSON parse error: {e}")))
}

fn strip_code_fences(s: &str) -> &str {
    if let Some(rest) = s.strip_prefix("```") {
        // Drop optional language tag on the first line (e.g., "json\n").
        let after_lang = match rest.find('\n') {
            Some(idx) => &rest[idx + 1..],
            None => rest,
        };
        if let Some(body) = after_lang.strip_suffix("```") {
            return body.trim();
        }
        return after_lang.trim();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Debug, PartialEq, Deserialize)]
    struct Sample {
        word: String,
        level: u8,
    }

    #[test]
    fn parses_clean_json() {
        let out: Sample = parse_json(r#"{"word":"invoice","level":1}"#).unwrap();
        assert_eq!(
            out,
            Sample {
                word: "invoice".to_string(),
                level: 1
            }
        );
    }

    #[test]
    fn parses_json_inside_code_fence() {
        let raw = "```json\n{\"word\":\"ticket\",\"level\":2}\n```";
        let out: Sample = parse_json(raw).unwrap();
        assert_eq!(out.word, "ticket");
        assert_eq!(out.level, 2);
    }

    #[test]
    fn parses_json_with_surrounding_text() {
        let raw = "Sure! Here is the result:\n{\"word\":\"coffee\",\"level\":1}\nHope this helps.";
        let out: Sample = parse_json(raw).unwrap();
        assert_eq!(out.word, "coffee");
    }

    #[test]
    fn rejects_malformed_json() {
        let err = parse_json::<Sample>("{\"word\": \"broken\", }").unwrap_err();
        assert!(matches!(err, LlmError::BadResponse(_)));
    }
}
