//! The loop between a sampler and a parser.

use anyhow::{bail, Result};
use common::{Parser, TokenId, Vocabulary};

/// Whatever picks the next token: a model, or a test.
pub trait Sampler {
    /// Pick the next token: one of `permitted`, which is ascending and never
    /// empty, or any other the parser answers for when asked.
    fn sample(&mut self, permitted: &[TokenId], parser: &dyn Parser) -> Result<TokenId>;
}

/// How a generation ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// The text is whole.
    Complete,
    /// The limit was reached first, in the middle of something.
    CutShort,
}

/// Generate until the text ends or `limit` tokens have been written, handing
/// each piece of it to `write`.
///
/// Every piece is permitted by the time it is written, so whatever has been
/// written is always the beginning of a legal text.
pub fn generate(
    parser: &mut dyn Parser,
    vocabulary: &Vocabulary<TokenId>,
    sampler: &mut dyn Sampler,
    limit: usize,
    mut write: impl FnMut(&str),
) -> Result<Ending> {
    let eos = vocabulary.get_eos_id();

    for _ in 0..limit {
        let permitted = parser.permitted();

        // With nothing left but to stop there is nothing to ask.
        let token = match permitted.as_slice() {
            [] => bail!("nothing may follow {:?}", parser.text()),
            [only] if *only == eos => eos,
            permitted => sampler.sample(permitted, parser)?,
        };

        if !parser.feed(token) {
            bail!("token {token} was sampled, but is not permitted");
        }

        if token == eos {
            return Ok(Ending::Complete);
        }

        write(vocabulary.get_token_by_id(token).unwrap_or_default());
    }

    Ok(match parser.is_complete() {
        true => Ending::Complete,
        false => Ending::CutShort,
    })
}
