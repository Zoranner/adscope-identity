use adscope_protocol::{User, UserStatus};

use super::helpers::user_attrs;

#[test]
fn user_attributes_write_person_id_to_the_configured_ad_attribute() {
    let user = User {
        person_id: "person-1001".to_string(),
        username: "zhangsan".to_string(),
        display_name: "Zhang San".to_string(),
        surname: "Zhang".to_string(),
        given_name: "San".to_string(),
        email: None,
        mobile: None,
        telephone: None,
        organizational_unit_id: "ou-rd".to_string(),
        status: UserStatus::Active,
        changed_revision: 1,
    };

    let attributes = user_attrs(&user, "extensionAttribute1", "example.com", "514");
    let person_id = attributes
        .iter()
        .find(|(name, _)| name == b"extensionAttribute1")
        .unwrap();

    assert!(person_id.1.contains(b"person-1001".as_slice()));
    assert!(
        !attributes
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case(b"employeeID"))
    );
}
