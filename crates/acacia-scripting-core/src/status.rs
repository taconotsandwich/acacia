/// Status codes returned by all `extern "C"` FFI functions.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusCode {
    Ok = 0,
    EntityDead = 1,
    ComponentNotFound = 2,
    ScriptNotFound = 3,
    InvalidArgument = 4,
    InternalError = 5,
    AlreadyExists = 6,
    MissingRequiredComponent = 7,
    PoolFull = 8,
    InvalidHandle = 9,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem;

    #[test]
    fn status_code_size() {
        assert_eq!(mem::size_of::<StatusCode>(), 4);
    }

    #[test]
    fn status_code_discriminants() {
        assert_eq!(StatusCode::Ok as u32, 0);
        assert_eq!(StatusCode::EntityDead as u32, 1);
        assert_eq!(StatusCode::ComponentNotFound as u32, 2);
        assert_eq!(StatusCode::ScriptNotFound as u32, 3);
        assert_eq!(StatusCode::InvalidArgument as u32, 4);
        assert_eq!(StatusCode::InternalError as u32, 5);
        assert_eq!(StatusCode::AlreadyExists as u32, 6);
        assert_eq!(StatusCode::MissingRequiredComponent as u32, 7);
        assert_eq!(StatusCode::PoolFull as u32, 8);
        assert_eq!(StatusCode::InvalidHandle as u32, 9);
    }
}
