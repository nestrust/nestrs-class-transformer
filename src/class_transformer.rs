use crate::{
    constants::defaultOptions, enums::TransformationType, interfaces::ClassTransformOptions,
    transform_operation_executor::TransformOperationExecutor,
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

#[derive(Debug, Clone, Copy, Default)]
pub struct ClassTransformer;

impl ClassTransformer {
    pub fn new() -> Self {
        Self
    }

    pub fn instanceToPlain<T>(
        &self,
        object: T,
        options: Option<ClassTransformOptions>,
    ) -> serde_json::Result<Value>
    where
        T: Serialize,
    {
        let value = serde_json::to_value(object)?;
        Ok(self.transformValue(
            TransformationType::CLASS_TO_PLAIN,
            None,
            value,
            Some(std::any::type_name::<T>()),
            options,
        ))
    }

    pub fn classToPlainFromExist<T, P>(
        &self,
        object: T,
        plainObject: P,
        options: Option<ClassTransformOptions>,
    ) -> serde_json::Result<Value>
    where
        T: Serialize,
        P: Serialize,
    {
        let source = serde_json::to_value(plainObject)?;
        let value = serde_json::to_value(object)?;
        Ok(self.transformValue(
            TransformationType::CLASS_TO_PLAIN,
            Some(source),
            value,
            Some(std::any::type_name::<T>()),
            options,
        ))
    }

    pub fn plainToInstance<T>(
        &self,
        plain: Value,
        options: Option<ClassTransformOptions>,
    ) -> serde_json::Result<T>
    where
        T: DeserializeOwned + Default + 'static,
    {
        let executor = TransformOperationExecutor::new(
            TransformationType::PLAIN_TO_CLASS,
            options.unwrap_or_else(defaultOptions),
        );
        let value = executor.transformDto(None, plain, Some(std::any::type_name::<T>()))?;
        serde_json::from_value(value)
    }

    pub fn plainToClassFromExist<T, V>(
        &self,
        clsObject: T,
        plain: V,
        options: Option<ClassTransformOptions>,
    ) -> serde_json::Result<T>
    where
        T: Serialize + DeserializeOwned + 'static,
        V: Serialize,
    {
        let source = serde_json::to_value(clsObject)?;
        let value = serde_json::to_value(plain)?;
        let executor = TransformOperationExecutor::new(
            TransformationType::PLAIN_TO_CLASS,
            options.unwrap_or_else(defaultOptions),
        );
        let value = executor.transformDto(Some(source), value, Some(std::any::type_name::<T>()))?;
        serde_json::from_value(value)
    }

    pub fn instanceToInstance<T>(
        &self,
        object: T,
        options: Option<ClassTransformOptions>,
    ) -> serde_json::Result<T>
    where
        T: Serialize + DeserializeOwned,
    {
        let value = serde_json::to_value(object)?;
        let value = self.transformValue(
            TransformationType::CLASS_TO_CLASS,
            None,
            value,
            Some(std::any::type_name::<T>()),
            options,
        );
        serde_json::from_value(value)
    }

    pub fn classToClassFromExist<T>(
        &self,
        object: T,
        fromObject: T,
        options: Option<ClassTransformOptions>,
    ) -> serde_json::Result<T>
    where
        T: Serialize + DeserializeOwned,
    {
        let source = serde_json::to_value(fromObject)?;
        let value = serde_json::to_value(object)?;
        let value = self.transformValue(
            TransformationType::CLASS_TO_CLASS,
            Some(source),
            value,
            Some(std::any::type_name::<T>()),
            options,
        );
        serde_json::from_value(value)
    }

    pub fn serialize<T>(
        &self,
        object: T,
        options: Option<ClassTransformOptions>,
    ) -> serde_json::Result<String>
    where
        T: Serialize,
    {
        serde_json::to_string(&self.instanceToPlain(object, options)?)
    }

    pub fn deserialize<T>(
        &self,
        json: &str,
        options: Option<ClassTransformOptions>,
    ) -> serde_json::Result<T>
    where
        T: DeserializeOwned + Default + 'static,
    {
        self.plainToInstance(serde_json::from_str(json)?, options)
    }

    pub fn deserializeArray<T>(
        &self,
        json: &str,
        options: Option<ClassTransformOptions>,
    ) -> serde_json::Result<Vec<T>>
    where
        T: DeserializeOwned + Default + 'static,
    {
        self.plainToInstanceArray(serde_json::from_str(json)?, options)
    }

    /// Transform a JSON array using the metadata of each element type.
    pub fn plainToInstanceArray<T>(
        &self,
        plain: Value,
        options: Option<ClassTransformOptions>,
    ) -> serde_json::Result<Vec<T>>
    where
        T: DeserializeOwned + 'static,
    {
        let executor = TransformOperationExecutor::new(
            TransformationType::PLAIN_TO_CLASS,
            options.unwrap_or_else(defaultOptions),
        );
        let value = executor.transformDto(None, plain, Some(std::any::type_name::<T>()))?;
        serde_json::from_value(value)
    }

    fn transformValue(
        &self,
        transformationType: TransformationType,
        source: Option<Value>,
        value: Value,
        targetType: Option<&str>,
        options: Option<ClassTransformOptions>,
    ) -> Value {
        let executor = TransformOperationExecutor::new(
            transformationType,
            options.unwrap_or_else(defaultOptions),
        );
        executor.transform(source, value, targetType, None, false, 0)
    }
}
