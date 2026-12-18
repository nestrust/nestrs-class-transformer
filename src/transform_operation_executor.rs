use crate::{
    enums::TransformationType,
    interfaces::{ClassTransformOptions, Strategy, TransformFnParams},
    storage::withDefaultMetadataStorage,
};
use serde_json::{Map, Value};

pub struct TransformOperationExecutor {
    transformationType: TransformationType,
    options: ClassTransformOptions,
}

impl TransformOperationExecutor {
    pub fn new(transformationType: TransformationType, options: ClassTransformOptions) -> Self {
        Self {
            transformationType,
            options,
        }
    }

    pub fn transform(
        &self,
        source: Option<Value>,
        value: Value,
        targetType: Option<&str>,
        _arrayType: Option<&str>,
        isMap: bool,
        level: usize,
    ) -> Value {
        self.transformInner(source, value, targetType, isMap, level, &mut false)
    }

    // JSON serialization of NaN and infinity yields null. Typed DTO decoding
    // must reject these conversions before Option<T> can treat them as absent.
    pub(crate) fn transformDto(
        &self,
        source: Option<Value>,
        value: Value,
        targetType: Option<&str>,
    ) -> serde_json::Result<Value> {
        let mut invalid_number = false;
        let value = self.transformInner(source, value, targetType, false, 0, &mut invalid_number);
        if invalid_number {
            return Err(serde::de::Error::custom(
                "invalid or non-finite Number input",
            ));
        }
        Ok(value)
    }

    fn transformInner(
        &self,
        source: Option<Value>,
        value: Value,
        targetType: Option<&str>,
        isMap: bool,
        level: usize,
        invalid_number: &mut bool,
    ) -> Value {
        match value {
            Value::Array(items) => Value::Array(
                items
                    .into_iter()
                    .enumerate()
                    .map(|(index, item)| {
                        let sub_source = source.as_ref().and_then(|src| src.get(index)).cloned();
                        self.transformInner(
                            sub_source,
                            item,
                            targetType,
                            false,
                            level + 1,
                            invalid_number,
                        )
                    })
                    .collect(),
            ),
            value if !isMap && matches!(targetType, Some("String" | "Number" | "Boolean")) => {
                let numeric = targetType == Some("Number") && !value.is_null();
                let result = transformPrimitive(value, targetType.unwrap());
                *invalid_number |= numeric && result.is_null();
                result
            }
            Value::Object(object) => {
                self.transformObject(source, object, targetType, isMap, level, invalid_number)
            }
            primitive => primitive,
        }
    }

    fn transformObject(
        &self,
        source: Option<Value>,
        object: Map<String, Value>,
        targetType: Option<&str>,
        isMap: bool,
        level: usize,
        invalid_number: &mut bool,
    ) -> Value {
        let keys = self.getKeys(targetType, &object, isMap);
        let mut new_value = source
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default();

        for key in keys {
            if key == "__proto__" || key == "constructor" {
                continue;
            }

            let (value_key, new_value_key, property_name) = self.resolveNames(targetType, &key);
            let incoming = object.get(&value_key);
            let is_missing = incoming.is_none();
            let sub_value = incoming.cloned().unwrap_or(Value::Null);
            let sub_source = new_value.get(&new_value_key).cloned();
            let type_name = self.findType(targetType, &property_name);

            let transform_key = if self.transformationType == TransformationType::PLAIN_TO_CLASS {
                new_value_key.clone()
            } else {
                key.clone()
            };

            let mut has_default = false;
            let final_value = if self.transformationType == TransformationType::CLASS_TO_PLAIN {
                let original = object
                    .get(&transform_key)
                    .cloned()
                    .unwrap_or_else(|| sub_value.clone());
                let transformed = self.applyCustomTransformations(
                    original.clone(),
                    targetType,
                    &transform_key,
                    Value::Object(object.clone()),
                );
                let selected = if transformed == original {
                    sub_value
                } else {
                    transformed
                };
                self.transformInner(
                    sub_source,
                    selected,
                    type_name.as_deref(),
                    false,
                    level + 1,
                    invalid_number,
                )
            } else if is_missing && self.options.exposeDefaultValues {
                let default = targetType
                    .and_then(|target| {
                        withDefaultMetadataStorage(|storage| {
                            storage
                                .findTypeMetadata(target, &property_name)
                                .and_then(|metadata| metadata.defaultValue)
                        })
                    })
                    .or(sub_source);
                has_default = default.is_some();
                default.unwrap_or(Value::Null)
            } else {
                let transformed = self.transformInner(
                    sub_source,
                    sub_value,
                    type_name.as_deref(),
                    false,
                    level + 1,
                    invalid_number,
                );
                self.applyCustomTransformations(
                    transformed,
                    targetType,
                    &transform_key,
                    Value::Object(object.clone()),
                )
            };

            // JSON has no undefined. Null supplied by the caller is always
            // distinct from a missing key; only the latter is an unset field.
            if !is_missing
                || has_default
                || !final_value.is_null()
                || self.options.exposeUnsetFields
            {
                new_value.insert(new_value_key, final_value);
            }
        }

        Value::Object(new_value)
    }

    fn resolveNames(&self, targetType: Option<&str>, key: &str) -> (String, String, String) {
        let mut new_value_key = key.to_string();
        let mut property_name = key.to_string();
        if !self.options.ignoreDecorators {
            if let Some(target) = targetType {
                if self.transformationType == TransformationType::PLAIN_TO_CLASS {
                    if let Some(expose) = withDefaultMetadataStorage(|storage| {
                        storage.findExposeMetadataByCustomName(target, key)
                    }) {
                        if let Some(property) = expose.propertyName {
                            property_name = property.clone();
                            new_value_key = property;
                        }
                    }
                } else if let Some(expose) =
                    withDefaultMetadataStorage(|storage| storage.findExposeMetadata(target, key))
                {
                    if let Some(name) = expose.options.name {
                        new_value_key = name;
                    }
                }
            }
        }
        (key.to_string(), new_value_key, property_name)
    }

    fn findType(&self, targetType: Option<&str>, propertyName: &str) -> Option<String> {
        targetType.and_then(|target| {
            withDefaultMetadataStorage(|storage| {
                storage
                    .findTypeMetadata(target, propertyName)
                    .and_then(|metadata| {
                        metadata
                            .typeFunction
                            .map(|f| f(None))
                            .or(metadata.reflectedType)
                    })
            })
        })
    }

    fn applyCustomTransformations(
        &self,
        mut value: Value,
        target: Option<&str>,
        key: &str,
        obj: Value,
    ) -> Value {
        let Some(target) = target else {
            return value;
        };
        let mut metadatas = withDefaultMetadataStorage(|storage| {
            storage.findTransformMetadatas(target, key, self.transformationType)
        });

        if let Some(version) = self.options.version {
            metadatas.retain(|metadata| {
                let since_ok = metadata
                    .options
                    .since
                    .map(|since| version >= since)
                    .unwrap_or(true);
                let until_ok = metadata
                    .options
                    .until
                    .map(|until| version < until)
                    .unwrap_or(true);
                since_ok && until_ok
            });
        }

        if let Some(option_groups) = self
            .options
            .groups
            .as_ref()
            .filter(|groups| !groups.is_empty())
        {
            metadatas.retain(|metadata| {
                metadata
                    .options
                    .groups
                    .as_ref()
                    .map(|groups| groups.iter().any(|group| option_groups.contains(group)))
                    .unwrap_or(true)
            });
        } else {
            metadatas.retain(|metadata| {
                metadata
                    .options
                    .groups
                    .as_ref()
                    .map(Vec::is_empty)
                    .unwrap_or(true)
            });
        }

        for metadata in metadatas {
            value = (metadata.transformFn)(TransformFnParams {
                value,
                key: key.to_string(),
                obj: obj.clone(),
                r#type: self.transformationType,
                options: self.options.clone(),
            });
        }

        value
    }

    fn getKeys(
        &self,
        target: Option<&str>,
        object: &Map<String, Value>,
        isMap: bool,
    ) -> Vec<String> {
        let mut strategy = target
            .map(|target| withDefaultMetadataStorage(|storage| storage.getStrategy(target)))
            .unwrap_or("none");
        if strategy == "none" {
            strategy = match self.options.strategy.unwrap_or(Strategy::exposeAll) {
                Strategy::excludeAll => "excludeAll",
                Strategy::exposeAll => "exposeAll",
            };
        }

        let mut keys = if strategy == "exposeAll" || isMap {
            object.keys().cloned().collect::<Vec<_>>()
        } else {
            Vec::new()
        };

        if isMap {
            return keys;
        }

        if let Some(target) = target {
            if self.options.ignoreDecorators && self.options.excludeExtraneousValues {
                let exposed = withDefaultMetadataStorage(|storage| {
                    storage.getExposedProperties(target, self.transformationType)
                });
                let excluded = withDefaultMetadataStorage(|storage| {
                    storage.getExcludedProperties(target, self.transformationType)
                });
                keys = exposed.into_iter().chain(excluded).collect();
            }

            if !self.options.ignoreDecorators {
                let mut exposed = withDefaultMetadataStorage(|storage| {
                    storage.getExposedProperties(target, self.transformationType)
                });
                if self.transformationType == TransformationType::PLAIN_TO_CLASS {
                    exposed = exposed
                        .into_iter()
                        .map(|key| {
                            withDefaultMetadataStorage(|storage| {
                                storage.findExposeMetadata(target, &key)
                            })
                            .and_then(|metadata| metadata.options.name)
                            .unwrap_or(key)
                        })
                        .collect();
                }
                if self.options.excludeExtraneousValues {
                    keys = exposed;
                } else {
                    keys.extend(exposed);
                }

                let excluded = withDefaultMetadataStorage(|storage| {
                    storage.getExcludedProperties(target, self.transformationType)
                });
                keys.retain(|key| !excluded.contains(key));

                if let Some(version) = self.options.version {
                    keys.retain(|key| {
                        withDefaultMetadataStorage(|storage| {
                            storage.findExposeMetadata(target, key)
                        })
                        .map(|metadata| {
                            let since_ok = metadata
                                .options
                                .since
                                .map(|since| version >= since)
                                .unwrap_or(true);
                            let until_ok = metadata
                                .options
                                .until
                                .map(|until| version < until)
                                .unwrap_or(true);
                            since_ok && until_ok
                        })
                        .unwrap_or(true)
                    });
                }

                if let Some(option_groups) = self
                    .options
                    .groups
                    .as_ref()
                    .filter(|groups| !groups.is_empty())
                {
                    keys.retain(|key| {
                        withDefaultMetadataStorage(|storage| {
                            storage.findExposeMetadata(target, key)
                        })
                        .map(|metadata| {
                            metadata
                                .options
                                .groups
                                .as_ref()
                                .map(|groups| {
                                    groups.iter().any(|group| option_groups.contains(group))
                                })
                                .unwrap_or(true)
                        })
                        .unwrap_or(true)
                    });
                } else {
                    keys.retain(|key| {
                        withDefaultMetadataStorage(|storage| {
                            storage.findExposeMetadata(target, key)
                        })
                        .map(|metadata| {
                            metadata
                                .options
                                .groups
                                .as_ref()
                                .map(Vec::is_empty)
                                .unwrap_or(true)
                        })
                        .unwrap_or(true)
                    });
                }
            }
        }

        if let Some(prefixes) = &self.options.excludePrefixes {
            keys.retain(|key| prefixes.iter().all(|prefix| !key.starts_with(prefix)));
        }

        let mut unique = Vec::new();
        for key in keys {
            if !unique.contains(&key) {
                unique.push(key);
            }
        }
        unique
    }
}

fn transformPrimitive(value: Value, target: &str) -> Value {
    if value.is_null() {
        return value;
    }
    match target {
        "String" => Value::String(match value {
            Value::String(value) => value,
            Value::Object(_) => "[object Object]".into(),
            Value::Number(value) => value
                .as_i64()
                .map(|v| v.to_string())
                .or_else(|| value.as_u64().map(|v| v.to_string()))
                .or_else(|| {
                    value
                        .as_f64()
                        .map(|v| if v == 0.0 { "0".into() } else { v.to_string() })
                })
                .unwrap_or_else(|| value.to_string()),
            scalar => scalar.to_string(),
        }),
        "Boolean" => Value::Bool(match value {
            Value::String(value) => !value.is_empty(),
            Value::Bool(value) => value,
            Value::Number(value) => value.as_f64().is_some_and(|value| value != 0.0),
            _ => true,
        }),
        "Number" => match value {
            Value::Number(_) => value,
            Value::Bool(value) => Value::from(u8::from(value)),
            Value::String(value) => {
                let value = value.trim_matches(|c: char| {
                    matches!(c, '\u{0009}'..='\u{000D}' | '\u{0020}' | '\u{00A0}' |
                        '\u{1680}' | '\u{2000}'..='\u{200A}' | '\u{2028}' | '\u{2029}' |
                        '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}')
                });
                if value.is_empty() {
                    return Value::from(0);
                }
                let radix = [
                    ("0x", 16),
                    ("0X", 16),
                    ("0o", 8),
                    ("0O", 8),
                    ("0b", 2),
                    ("0B", 2),
                ]
                .into_iter()
                .find_map(|(prefix, radix)| value.strip_prefix(prefix).map(|v| (v, radix)));
                let number = if let Some((digits, radix)) = radix {
                    (!digits.is_empty()).then_some(digits).and_then(|digits| {
                        digits.chars().try_fold(0.0, |n, c| {
                            c.to_digit(radix)
                                .map(|digit| n * f64::from(radix) + f64::from(digit))
                        })
                    })
                } else {
                    value.parse::<f64>().ok()
                };
                number.map(jsonNumber).unwrap_or(Value::Null)
            }
            _ => Value::Null,
        },
        _ => value,
    }
}

fn jsonNumber(value: f64) -> Value {
    // Use integral JSON tokens for Serde integer DTOs. Strict ranges avoid
    // overflow at the f64 boundaries, which round i64::MAX/u64::MAX up.
    if value.fract() == 0.0 && value.is_finite() {
        if value >= i64::MIN as f64 && value < -(i64::MIN as f64) {
            return Value::from(value as i64);
        }
        if value >= 0.0 && value < (u64::MAX as f64) {
            return Value::from(value as u64);
        }
    }
    serde_json::Number::from_f64(value)
        .map(Value::Number)
        .unwrap_or(Value::Null)
}
