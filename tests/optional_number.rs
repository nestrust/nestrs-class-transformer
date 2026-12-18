use class_transformer::{Type, plainToInstance, plainToInstanceArray};
use serde::Deserialize;
use serde_json::json;

#[derive(Default, Deserialize)]
struct Click {
    position: Option<i32>,
}

#[test]
fn optional_number_distinguishes_invalid_input_from_absence() {
    Type(
        std::any::type_name::<Click>(),
        "position",
        Some("Number"),
        None,
        Default::default(),
        None,
    );
    for input in [json!({}), json!({"position": null})] {
        assert_eq!(
            plainToInstance::<Click>(input, None).unwrap().position,
            None
        );
    }
    for input in [json!(2), json!("2")] {
        let dto = plainToInstance::<Click>(json!({"position": input}), None).unwrap();
        assert_eq!(dto.position, Some(2));
    }
    for invalid in ["abc", "NaN", "Infinity", "1e999", "0xZZ"] {
        let input = json!({"position": invalid});
        assert!(plainToInstance::<Click>(input.clone(), None).is_err());
        assert!(plainToInstanceArray::<Click>(json!([{}, input]), None).is_err());
    }
}
