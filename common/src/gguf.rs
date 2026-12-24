//! The vocabulary inside a GGUF file.
//!
//! A model carries its own tokens, in the metadata its file starts with, so
//! nothing has to be kept next to it. `warden` asks llama.cpp for them; this is
//! for whoever has the file and not the library, which is the browser. It takes
//! the beginning of the file, as far as it has been read.
//!
//! Only the vocabularies that write a blank as `▁` are understood, which is
//! those of the Gemma and Llama families.

use std::fmt;

use kernel::Vocabulary;

use crate::language::TokenId;

const TOKENS: &str = "tokenizer.ggml.tokens";
const TOKEN_TYPES: &str = "tokenizer.ggml.token_type";
const MODEL: &str = "tokenizer.ggml.model";

const MODELS: &[&str] = &["llama", "gemma4"];

const STRING: u32 = 8;
const ARRAY: u32 = 9;
const INTEGER: u32 = 5;

/// The types of a token that is no text: unknown, control and byte. The last
/// is text of a kind, but whatever a single byte can spell has a token of its
/// own.
const NO_TEXT: &[i32] = &[2, 3, 6];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GgufError {
    /// The metadata goes on after what was given.
    Truncated,
    Unsupported(String),
}

impl fmt::Display for GgufError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => f.write_str("the file ends before its vocabulary does"),
            Self::Unsupported(what) => f.write_str(what),
        }
    }
}

impl std::error::Error for GgufError {}

/// The vocabulary of the model whose file starts with `bytes`, where a text
/// ends with `eos_id`.
pub fn read_vocabulary(bytes: &[u8], eos_id: TokenId) -> Result<Vocabulary<TokenId>, GgufError> {
    let mut reader = Reader { rest: bytes };

    if reader.take(4)? != b"GGUF" {
        return Err(GgufError::Unsupported("this is not a GGUF file".into()));
    }

    let _version = reader.u32()?;
    let _tensors = reader.u64()?;
    let entries = reader.u64()?;

    let mut tokens: Option<Vec<&[u8]>> = None;
    let mut types: Option<Vec<i32>> = None;

    for _ in 0..entries {
        let key = reader.string()?;
        let kind = reader.u32()?;

        match (std::str::from_utf8(key).unwrap_or_default(), kind) {
            (MODEL, STRING) => {
                let model = String::from_utf8_lossy(reader.string()?);

                if !MODELS.contains(&&*model) {
                    return Err(GgufError::Unsupported(format!(
                        "a vocabulary of the kind {model:?} cannot be read"
                    )));
                }
            }
            (TOKENS, ARRAY) => tokens = Some(reader.strings()?),
            (TOKEN_TYPES, ARRAY) => types = Some(reader.integers()?),
            (_, kind) => reader.skip(kind)?,
        }

        if let (Some(tokens), Some(types)) = (&tokens, &types) {
            let texts = tokens
                .iter()
                .zip(types)
                .zip(0..)
                .filter(|((_, kind), _)| !NO_TEXT.contains(kind))
                .map(|((token, _), id)| (String::from_utf8_lossy(token).replace('▁', " "), id));

            return Ok(Vocabulary::from_tokens(texts, eos_id));
        }
    }

    Err(GgufError::Unsupported("there is no vocabulary".into()))
}

struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8], GgufError> {
        let (taken, rest) = self
            .rest
            .split_at_checked(length)
            .ok_or(GgufError::Truncated)?;

        self.rest = rest;

        Ok(taken)
    }

    fn u32(&mut self) -> Result<u32, GgufError> {
        let bytes = self.take(4)?.try_into().expect("four bytes were taken");

        Ok(u32::from_le_bytes(bytes))
    }

    fn u64(&mut self) -> Result<u64, GgufError> {
        let bytes = self.take(8)?.try_into().expect("eight bytes were taken");

        Ok(u64::from_le_bytes(bytes))
    }

    /// A length, which nothing in memory can be longer than.
    fn length(&mut self) -> Result<usize, GgufError> {
        usize::try_from(self.u64()?).map_err(|_| GgufError::Truncated)
    }

    fn string(&mut self) -> Result<&'a [u8], GgufError> {
        let length = self.length()?;

        self.take(length)
    }

    /// The kind and the length of an array, whose items follow.
    fn array(&mut self) -> Result<(u32, usize), GgufError> {
        Ok((self.u32()?, self.length()?))
    }

    fn strings(&mut self) -> Result<Vec<&'a [u8]>, GgufError> {
        match self.array()? {
            (STRING, length) => (0..length).map(|_| self.string()).collect(),
            _ => Err(GgufError::Unsupported("the tokens are not text".into())),
        }
    }

    fn integers(&mut self) -> Result<Vec<i32>, GgufError> {
        match self.array()? {
            (INTEGER, length) => (0..length).map(|_| Ok(self.u32()? as i32)).collect(),
            _ => Err(GgufError::Unsupported(
                "the token types are no numbers".into(),
            )),
        }
    }

    fn skip(&mut self, kind: u32) -> Result<(), GgufError> {
        match kind {
            STRING => self.string().map(|_| ()),
            ARRAY => match self.array()? {
                (STRING, length) => (0..length).try_for_each(|_| self.string().map(|_| ())),
                (kind, length) => {
                    let size = size(kind)?.checked_mul(length);

                    self.take(size.ok_or(GgufError::Truncated)?).map(|_| ())
                }
            },
            kind => self.take(size(kind)?).map(|_| ()),
        }
    }
}

/// How many bytes a number of `kind` takes.
fn size(kind: u32) -> Result<usize, GgufError> {
    match kind {
        0 | 1 | 7 => Ok(1),
        2 | 3 => Ok(2),
        4..=6 => Ok(4),
        10..=12 => Ok(8),
        _ => Err(GgufError::Unsupported(format!(
            "there is no value of the kind {kind}"
        ))),
    }
}
