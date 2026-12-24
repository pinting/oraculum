//! The vocabulary is read out of the beginning of a model.

use common::gguf::{read_vocabulary, GgufError};
use common::testing;

const TOKENS: &[(&str, i32)] = &[
    ("<pad>", 3),
    ("<eos>", 3),
    ("a", 1),
    ("▁a", 1),
    ("<0x41>", 6),
    ("\n", 4),
];

#[test]
fn tokens_are_read_as_the_text_they_stand_for() {
    let file = testing::gguf("llama", TOKENS);
    let vocabulary = read_vocabulary(&file, 1).unwrap();

    assert_eq!(vocabulary.get_ids(), &[2, 3, 5]);
    assert_eq!(vocabulary.get_token_by_id(3), Some(" a"));
    assert_eq!(vocabulary.get_eos_id(), 1);
}

#[test]
fn a_part_of_the_file_is_told_from_a_wrong_one() {
    let file = testing::gguf("llama", TOKENS);
    let error = |bytes: &[u8]| read_vocabulary(bytes, 1).err();

    for length in [0, 10, 40, file.len() - 1] {
        assert_eq!(error(&file[..length]), Some(GgufError::Truncated));
    }

    assert!(matches!(
        error(b"a model of another kind"),
        Some(GgufError::Unsupported(_))
    ));
    assert!(matches!(
        error(&testing::gguf("gpt2", TOKENS)),
        Some(GgufError::Unsupported(_))
    ));
}
