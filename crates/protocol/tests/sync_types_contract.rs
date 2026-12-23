use adscope_protocol::{
    CredentialBatch, CredentialEntry, DirectoryBatch, SyncChannel, SyncerConfirmRequest, UserStatus,
};
use serde::{
    Serialize,
    ser::{self, Impossible, SerializeSeq, SerializeStruct, Serializer},
};
use std::{error::Error, fmt};

#[test]
fn credential_debug_output_does_not_include_password_payload() {
    let batch = CredentialBatch {
        server_revision: 12,
        batch_revision: 12,
        credentials: vec![CredentialEntry {
            person_id: "person-1001".to_string(),
            plaintext_password: "Secret123!".to_string(),
            status: UserStatus::Active,
            changed_revision: 12,
        }],
        has_more: false,
    };

    let output = format!("{batch:?}");

    assert!(!output.contains("Secret123!"));
    assert!(output.contains("[redacted]"));
}

#[test]
fn credential_wire_json_includes_password_payload() {
    let batch = CredentialBatch {
        server_revision: 12,
        batch_revision: 12,
        credentials: vec![CredentialEntry {
            person_id: "person-1001".to_string(),
            plaintext_password: "Secret123!".to_string(),
            status: UserStatus::Active,
            changed_revision: 12,
        }],
        has_more: false,
    };

    let output = to_test_json(&batch);

    assert!(output.contains("\"plaintext_password\":\"Secret123!\""));
}

#[test]
fn paged_batches_are_confirmed_at_batch_revision_not_server_revision() {
    let batch = DirectoryBatch {
        server_revision: 20,
        batch_revision: 12,
        organizational_units: Vec::new(),
        organizational_unit_dns: std::collections::BTreeMap::new(),
        users: Vec::new(),
        groups: Vec::new(),
        deleted_users: Vec::new(),
        has_more: true,
    };

    let confirm = SyncerConfirmRequest {
        domain_id: "domain-a".to_string(),
        channel: SyncChannel::Directory,
        target_revision: batch.confirm_revision(),
        success: true,
        error_code: None,
    };

    assert!(batch.has_more);
    assert!(batch.server_revision > batch.batch_revision);
    assert_eq!(confirm.target_revision, 12);
}

#[test]
fn sync_channel_serializes_with_stable_names() {
    assert_eq!(
        to_test_json(&SyncChannel::Directory),
        "\"directory\"".to_string()
    );
    assert_eq!(
        to_test_json(&SyncChannel::Credential),
        "\"credential\"".to_string()
    );
}

fn to_test_json<T: Serialize>(value: &T) -> String {
    value.serialize(TestJsonSerializer).unwrap()
}

struct TestJsonSerializer;

#[derive(Debug)]
struct TestJsonError(&'static str);

impl fmt::Display for TestJsonError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0)
    }
}

impl Error for TestJsonError {}

impl ser::Error for TestJsonError {
    fn custom<T: fmt::Display>(_message: T) -> Self {
        Self("unsupported serialization")
    }
}

impl Serializer for TestJsonSerializer {
    type Ok = String;
    type Error = TestJsonError;
    type SerializeSeq = TestJsonSeq;
    type SerializeTuple = Impossible<String, TestJsonError>;
    type SerializeTupleStruct = Impossible<String, TestJsonError>;
    type SerializeTupleVariant = Impossible<String, TestJsonError>;
    type SerializeMap = Impossible<String, TestJsonError>;
    type SerializeStruct = TestJsonStruct;
    type SerializeStructVariant = Impossible<String, TestJsonError>;

    fn serialize_bool(self, _value: bool) -> Result<Self::Ok, Self::Error> {
        Ok(_value.to_string())
    }

    fn serialize_i8(self, _value: i8) -> Result<Self::Ok, Self::Error> {
        Err(TestJsonError("unsupported serialization"))
    }

    fn serialize_i16(self, _value: i16) -> Result<Self::Ok, Self::Error> {
        Err(TestJsonError("unsupported serialization"))
    }

    fn serialize_i32(self, _value: i32) -> Result<Self::Ok, Self::Error> {
        Err(TestJsonError("unsupported serialization"))
    }

    fn serialize_i64(self, _value: i64) -> Result<Self::Ok, Self::Error> {
        Err(TestJsonError("unsupported serialization"))
    }

    fn serialize_u8(self, _value: u8) -> Result<Self::Ok, Self::Error> {
        Ok(_value.to_string())
    }

    fn serialize_u16(self, _value: u16) -> Result<Self::Ok, Self::Error> {
        Ok(_value.to_string())
    }

    fn serialize_u32(self, _value: u32) -> Result<Self::Ok, Self::Error> {
        Ok(_value.to_string())
    }

    fn serialize_u64(self, _value: u64) -> Result<Self::Ok, Self::Error> {
        Ok(_value.to_string())
    }

    fn serialize_f32(self, _value: f32) -> Result<Self::Ok, Self::Error> {
        Err(TestJsonError("unsupported serialization"))
    }

    fn serialize_f64(self, _value: f64) -> Result<Self::Ok, Self::Error> {
        Err(TestJsonError("unsupported serialization"))
    }

    fn serialize_char(self, _value: char) -> Result<Self::Ok, Self::Error> {
        Ok(format!("\"{_value}\""))
    }

    fn serialize_str(self, value: &str) -> Result<Self::Ok, Self::Error> {
        Ok(format!(
            "\"{}\"",
            value.replace('\\', "\\\\").replace('"', "\\\"")
        ))
    }

    fn serialize_bytes(self, _value: &[u8]) -> Result<Self::Ok, Self::Error> {
        Err(TestJsonError("unsupported serialization"))
    }

    fn serialize_none(self) -> Result<Self::Ok, Self::Error> {
        Ok("null".to_string())
    }

    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<Self::Ok, Self::Error> {
        value.serialize(self)
    }

    fn serialize_unit(self) -> Result<Self::Ok, Self::Error> {
        Ok("null".to_string())
    }

    fn serialize_unit_struct(self, _name: &'static str) -> Result<Self::Ok, Self::Error> {
        Ok("null".to_string())
    }

    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
    ) -> Result<Self::Ok, Self::Error> {
        self.serialize_str(variant)
    }

    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _value: &T,
    ) -> Result<Self::Ok, Self::Error> {
        Err(TestJsonError("unsupported serialization"))
    }

    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _value: &T,
    ) -> Result<Self::Ok, Self::Error> {
        Err(TestJsonError("unsupported serialization"))
    }

    fn serialize_seq(self, _len: Option<usize>) -> Result<Self::SerializeSeq, Self::Error> {
        Ok(TestJsonSeq { values: Vec::new() })
    }

    fn serialize_tuple(self, _len: usize) -> Result<Self::SerializeTuple, Self::Error> {
        Err(TestJsonError("unsupported serialization"))
    }

    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleStruct, Self::Error> {
        Err(TestJsonError("unsupported serialization"))
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleVariant, Self::Error> {
        Err(TestJsonError("unsupported serialization"))
    }

    fn serialize_map(self, _len: Option<usize>) -> Result<Self::SerializeMap, Self::Error> {
        Err(TestJsonError("unsupported serialization"))
    }

    fn serialize_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStruct, Self::Error> {
        Ok(TestJsonStruct { fields: Vec::new() })
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStructVariant, Self::Error> {
        Err(TestJsonError("unsupported serialization"))
    }
}

struct TestJsonSeq {
    values: Vec<String>,
}

impl SerializeSeq for TestJsonSeq {
    type Ok = String;
    type Error = TestJsonError;

    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Self::Error> {
        self.values.push(value.serialize(TestJsonSerializer)?);
        Ok(())
    }

    fn end(self) -> Result<Self::Ok, Self::Error> {
        Ok(format!("[{}]", self.values.join(",")))
    }
}

struct TestJsonStruct {
    fields: Vec<(&'static str, String)>,
}

impl SerializeStruct for TestJsonStruct {
    type Ok = String;
    type Error = TestJsonError;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Self::Error> {
        self.fields
            .push((key, value.serialize(TestJsonSerializer)?));
        Ok(())
    }

    fn end(self) -> Result<Self::Ok, Self::Error> {
        let fields = self
            .fields
            .into_iter()
            .map(|(key, value)| format!("\"{key}\":{value}"))
            .collect::<Vec<_>>()
            .join(",");
        Ok(format!("{{{fields}}}"))
    }
}
