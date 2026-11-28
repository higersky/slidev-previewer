use std::fmt;
use std::io;

/// Errors returned by archive packing, extraction or inspection.
///
/// `Invalid` carries a catalog key plus its interpolation arguments so that
/// messages stay in `locales/zh-CN.json` instead of source code.
#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Zip(zip::result::ZipError),
    Json(serde_json::Error),
    Invalid {
        key: &'static str,
        args: Vec<(&'static str, String)>,
    },
}

impl Error {
    pub(crate) fn invalid(key: &'static str, args: &[(&'static str, String)]) -> Self {
        Self::Invalid {
            key,
            args: args.to_vec(),
        }
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<zip::result::ZipError> for Error {
    fn from(error: zip::result::ZipError) -> Self {
        Self::Zip(error)
    }
}

impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(error) => formatter.write_str(&crate::i18n::format(
                "core.error.io",
                &[("error", &error.to_string())],
            )),
            Error::Zip(error) => formatter.write_str(&crate::i18n::format(
                "core.error.zip",
                &[("error", &error.to_string())],
            )),
            Error::Json(error) => formatter.write_str(&crate::i18n::format(
                "core.error.json",
                &[("error", &error.to_string())],
            )),
            Error::Invalid { key, args } => {
                let args: Vec<(&str, &str)> = args
                    .iter()
                    .map(|(name, value)| (*name, value.as_str()))
                    .collect();
                formatter.write_str(&crate::i18n::format(key, &args))
            }
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(error) => Some(error),
            Error::Zip(error) => Some(error),
            Error::Json(error) => Some(error),
            Error::Invalid { .. } => None,
        }
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
