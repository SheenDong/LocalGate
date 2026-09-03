pub mod backup;
pub mod claude;
pub mod claude_desktop;
pub mod codex;
pub mod opencode;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientStatus {
    pub id: String,
    pub installed: bool,
    pub version: Option<String>,
    pub managed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakeoverResource {
    pub path: String,
    pub updated_contents: Vec<u8>,
}

impl serde::Serialize for TakeoverResource {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut state = serializer.serialize_struct("TakeoverResource", 2)?;
        state.serialize_field("path", &self.path)?;
        state.serialize_field("updatedContents", &self.updated_contents)?;
        state.end()
    }
}

impl<'de> serde::Deserialize<'de> for TakeoverResource {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Raw {
            path: String,
            updated_contents: Vec<u8>,
        }
        let raw = Raw::deserialize(deserializer)?;
        Ok(Self {
            path: raw.path,
            updated_contents: raw.updated_contents,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakeoverPlan {
    pub client_id: String,
    pub path: String,
    pub original_checksum: String,
    pub updated_contents: Vec<u8>,
    pub resource: Option<TakeoverResource>,
}

impl serde::Serialize for TakeoverPlan {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut state = serializer.serialize_struct("TakeoverPlan", 5)?;
        state.serialize_field("clientId", &self.client_id)?;
        state.serialize_field("path", &self.path)?;
        state.serialize_field("originalChecksum", &self.original_checksum)?;
        state.serialize_field("updatedContents", &self.updated_contents)?;
        state.serialize_field("resource", &self.resource)?;
        state.end()
    }
}

impl<'de> serde::Deserialize<'de> for TakeoverPlan {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Raw {
            client_id: String,
            path: String,
            original_checksum: String,
            updated_contents: Vec<u8>,
            resource: Option<TakeoverResource>,
        }
        let raw = Raw::deserialize(deserializer)?;
        Ok(Self {
            client_id: raw.client_id,
            path: raw.path,
            original_checksum: raw.original_checksum,
            updated_contents: raw.updated_contents,
            resource: raw.resource,
        })
    }
}
