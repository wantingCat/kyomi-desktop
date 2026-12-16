use super::*;

// ---------------------------------------------------------------------------
// AnkiConnect v6 Loopback HTTP Client
// ---------------------------------------------------------------------------

pub struct AnkiClient {
    http: reqwest::Client,
    url: String,
    api_key: String,
}

impl AnkiClient {
    pub fn new(url: &str, api_key: &str) -> Result<Self> {
        let clean_url = if url.trim().is_empty() {
            "http://127.0.0.1:8765".to_string()
        } else {
            url.trim().to_string()
        };
        let http = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(3))
            .build()?;
        Ok(Self {
            http,
            url: clean_url,
            api_key: api_key.trim().to_string(),
        })
    }

    pub fn from_config(cfg: &AnkiConfig) -> Result<Self> {
        Self::new(&cfg.url, &cfg.api_key)
    }

    async fn invoke(&self, action: &str, params: Value, timeout_secs: u64) -> Result<Value> {
        let mut body = json!({
            "action": action,
            "version": 6,
            "params": params,
        });
        if !self.api_key.is_empty() {
            body["key"] = Value::String(self.api_key.clone());
        }
        let resp = self
            .http
            .post(&self.url)
            .json(&body)
            .timeout(Duration::from_secs(timeout_secs))
            .send()
            .await
            .map_err(|e| {
                if e.is_connect() || e.is_timeout() {
                    anyhow!(
                        "Could not reach AnkiConnect at {}. Make sure Anki is open with the AnkiConnect add-on (code 2055492159).",
                        self.url
                    )
                } else {
                    anyhow!("AnkiConnect request failed: {e}")
                }
            })?;

        if !resp.status().is_success() {
            bail!("AnkiConnect HTTP {}", resp.status());
        }
        let parsed: Value = resp
            .json()
            .await
            .context("Invalid JSON reply from AnkiConnect")?;
        if let Some(err_val) = parsed.get("error").filter(|v| !v.is_null()) {
            let msg = err_val
                .as_str()
                .map(String::from)
                .unwrap_or_else(|| err_val.to_string());
            bail!("AnkiConnect error ({action}): {msg}");
        }
        Ok(parsed.get("result").cloned().unwrap_or(Value::Null))
    }

    pub async fn version(&self) -> Result<i64> {
        let v = self.invoke("version", json!({}), 4).await?;
        v.as_i64().ok_or_else(|| anyhow!("Unexpected AnkiConnect version reply"))
    }

    pub async fn deck_names(&self) -> Result<Vec<String>> {
        let v = self.invoke("deckNames", json!({}), 5).await?;
        Ok(serde_json::from_value(v).unwrap_or_default())
    }

    pub async fn model_names(&self) -> Result<Vec<String>> {
        let v = self.invoke("modelNames", json!({}), 5).await?;
        Ok(serde_json::from_value(v).unwrap_or_default())
    }

    pub async fn model_field_names(&self, model_name: &str) -> Result<Vec<String>> {
        let v = self
            .invoke("modelFieldNames", json!({ "modelName": model_name }), 5)
            .await?;
        Ok(serde_json::from_value(v).unwrap_or_default())
    }

    pub async fn create_deck(&self, deck: &str) -> Result<i64> {
        let v = self
            .invoke("createDeck", json!({ "deck": deck }), 5)
            .await?;
        Ok(v.as_i64().unwrap_or(0))
    }

    pub async fn create_kyomi_model(&self) -> Result<()> {
        let _ = self
            .invoke(
                "createModel",
                json!({
                    "modelName": KYOMI_DEFAULT_MODEL,
                    "inOrderFields": KYOMI_MODEL_FIELDS,
                    "css": kyomi_card_css(),
                    "isCloze": false,
                    "cardTemplates": [
                        {
                            "Name": "Kyomi Card",
                            "Front": kyomi_card_front_html(),
                            "Back": kyomi_card_back_html(),
                        }
                    ]
                }),
                10,
            )
            .await?;
        Ok(())
    }

    pub async fn refresh_kyomi_model_styling(&self) -> Result<()> {
        let _ = self
            .invoke(
                "updateModelStyling",
                json!({
                    "model": {
                        "name": KYOMI_DEFAULT_MODEL,
                        "css": kyomi_card_css(),
                    }
                }),
                8,
            )
            .await;
        let _ = self
            .invoke(
                "updateModelTemplates",
                json!({
                    "model": {
                        "name": KYOMI_DEFAULT_MODEL,
                        "templates": {
                            "Kyomi Card": {
                                "Front": kyomi_card_front_html(),
                                "Back": kyomi_card_back_html(),
                            }
                        }
                    }
                }),
                8,
            )
            .await;
        Ok(())
    }

    pub async fn find_notes(&self, query: &str) -> Result<Vec<i64>> {
        let v = self
            .invoke("findNotes", json!({ "query": query }), 6)
            .await?;
        Ok(serde_json::from_value(v).unwrap_or_default())
    }

    pub async fn store_media_file(&self, filename: &str, bytes: &[u8]) -> Result<String> {
        let b64 = encode_base64(bytes);
        let v = self
            .invoke(
                "storeMediaFile",
                json!({
                    "filename": filename,
                    "data": b64,
                }),
                20,
            )
            .await?;
        Ok(v.as_str().unwrap_or(filename).to_string())
    }

    pub async fn retrieve_media_file(&self, filename: &str) -> Result<Option<String>> {
        let v = self
            .invoke("retrieveMediaFile", json!({ "filename": filename }), 10)
            .await?;
        if v.is_boolean() || v.is_null() {
            return Ok(None);
        }
        Ok(v.as_str().map(String::from))
    }

    pub async fn add_note(
        &self,
        deck_name: &str,
        model_name: &str,
        fields: &HashMap<String, String>,
        tags: &[String],
        allow_duplicate: bool,
    ) -> Result<i64> {
        let v = self
            .invoke(
                "addNote",
                json!({
                    "note": {
                        "deckName": deck_name,
                        "modelName": model_name,
                        "fields": fields,
                        "options": {
                            "allowDuplicate": allow_duplicate,
                            "duplicateScope": "deck",
                        },
                        "tags": tags,
                    }
                }),
                15,
            )
            .await?;
        v.as_i64()
            .ok_or_else(|| anyhow!("AnkiConnect did not return a note ID"))
    }

    pub async fn update_note_fields(
        &self,
        note_id: i64,
        fields: &HashMap<String, String>,
    ) -> Result<()> {
        let _ = self
            .invoke(
                "updateNoteFields",
                json!({
                    "note": {
                        "id": note_id,
                        "fields": fields,
                    }
                }),
                10,
            )
            .await?;
        Ok(())
    }

    pub async fn delete_notes(&self, note_ids: &[i64]) -> Result<()> {
        let _ = self
            .invoke("deleteNotes", json!({ "notes": note_ids }), 10)
            .await?;
        Ok(())
    }

    pub async fn gui_browse(&self, query: &str) -> Result<()> {
        let _ = self
            .invoke("guiBrowse", json!({ "query": query }), 6)
            .await?;
        Ok(())
    }
}
