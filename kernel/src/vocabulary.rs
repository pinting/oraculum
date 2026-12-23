//! The token table every index is built against.
//!
//! Loaded from the tiktoken format - one `<base64 token> <id>` per line - and
//! kept as the three lookups the rest of the crate needs: id to token, for
//! reporting what a head matched; token to id, for accepting input; and
//! position to id, because the two base structures enumerate the vocabulary in
//! order and report their hits by position rather than by id.
//!
//! The EOS token is dropped on load. Indexes use it as their own terminator -
//! an accepting `Expression` node offers it as a self loop - so it must not
//! also be matchable as text.

use std::io::{self, BufRead, BufReader, Write};
use std::fs::File;
use std::sync::Arc;
use rustc_hash::{FxHashMap as HashMap};

use base64::{Engine, engine::general_purpose::STANDARD};

use crate::number::Number;

pub struct Vocabulary<T> {
    token_to_id: HashMap<Arc<str>, T>,
    id_to_token: HashMap<T, Arc<str>>,
    idx_to_id: HashMap<usize, T>,
    tokens: Vec<Arc<str>>,
    ids: Vec<T>,
    eos_id: T,
}

impl<T> Vocabulary<T> where T: Number {
    fn empty(eos_id: T) -> Self {
        Self {
            token_to_id: HashMap::default(),
            id_to_token: HashMap::default(),
            idx_to_id: HashMap::default(),
            tokens: Vec::new(),
            ids: Vec::new(),
            eos_id,
        }
    }

    /// Take one token, unless it is the terminator, empty, or not text.
    fn insert(&mut self, token: Vec<u8>, id: T) {
        let Ok(token) = String::from_utf8(token) else { return };

        if token.is_empty() || id == self.eos_id {
            return;
        }

        let token: Arc<str> = Arc::from(token);
        let idx = self.tokens.len();

        self.token_to_id.insert(token.clone(), id);
        self.id_to_token.insert(id, token.clone());
        self.idx_to_id.insert(idx, id);
        self.tokens.push(token);
        self.ids.push(id);
    }

    fn _process_lines<I>(vocabulary: &mut Self, lines: I) -> Option<()>
    where
        I: Iterator<Item = Result<String, std::io::Error>>,
    {
        for line in lines {
            let line = line.ok()?;
            let parts: Vec<&str> = line.split_whitespace().collect();

            if parts.len() != 2 {
                continue;
            }

            let (token, id) = (parts[0], parts[1]);

            let Ok(token) = STANDARD.decode(token) else { continue };
            let Ok(id) = id.parse::<usize>() else { continue };

            vocabulary.insert(token, T::from_usize(id));
        }
        Some(())
    }

    pub fn from_file_path(file_path: &str, eos_id: T) -> Option<Self> {
        let file = File::open(file_path).ok()?;
        let reader = BufReader::new(file);
        
        let mut vocabulary = Self::empty(eos_id);

        Self::_process_lines(&mut vocabulary, reader.lines())?;

        Some(vocabulary)
    }

    /// Build from `(bytes, id)` pairs, for a caller that has the table already -
    /// one read off a loaded model, say.
    ///
    /// The same rules hold as for a file: the terminator is dropped, and so is
    /// a token that is not UTF-8 on its own, because no index could spell it.
    pub fn from_tokens<I, B>(tokens: I, eos_id: T) -> Self
    where
        I: IntoIterator<Item = (B, T)>,
        B: Into<Vec<u8>>,
    {
        let mut vocabulary = Self::empty(eos_id);

        for (token, id) in tokens {
            vocabulary.insert(token.into(), id);
        }

        vocabulary
    }

    /// `eos_id` for the models this was built against: 1 for the pre-trained
    /// Gemma 3 vocabulary, 106 for the instruction-tuned one.
    pub fn new(data: &[u8], eos_id: T) -> Option<Self> {
        let mut vocabulary = Self::empty(eos_id);

        let text = std::str::from_utf8(data).ok()?;
        let lines_iter = text.lines().map(|s| Ok(s.to_string()));

        Self::_process_lines(&mut vocabulary, lines_iter)?;

        Some(vocabulary)
    }
    
    /// Write the vocabulary in tiktoken format: one `<base64 token> <id>` per
    /// line.
    pub fn write_tiktoken(&self, mut writer: impl Write) -> io::Result<()> {
        for (token, id) in self.tokens.iter().zip(&self.ids) {
            writeln!(
                writer,
                "{} {}",
                STANDARD.encode(token.as_bytes()),
                id.to_usize()
            )?;
        }

        Ok(())
    }

    #[inline(always)]
    pub fn get_tokens(&self) -> &Vec<Arc<str>> {
        &self.tokens
    }

    #[inline(always)]
    pub fn get_eos_id(&self) -> T {
        self.eos_id
    }

    #[inline(always)]
    pub fn get_ids(&self) -> &Vec<T> {
        &self.ids
    }

    #[inline(always)]
    pub fn get_token_by_id(&self, id: T) -> Option<&str> {
        self.id_to_token.get(&id).map(|s| &**s)
    }

    #[inline(always)]
    pub fn get_token_by_idx(&self, idx: usize) -> Option<&str> {
        self.tokens.get(idx).map(|s| &**s)
    }

    #[inline(always)]
    pub fn get_id_by_idx(&self, idx: usize) -> Option<T> {
        let token = self.idx_to_id.get(&idx);

        let Some(id) = token else {
            return None;
        };

        Some(id.clone())
    }

    #[inline(always)]
    pub fn get_id_by_token(&self, token: &str) -> Option<T> {
        let token = self.token_to_id.get(token);

        let Some(token) = token else {
            return None;
        };

        Some(token.clone())
    }
}
