# [quote-ends-sentence]

**Text:** "You gain X life. Create X 1/1 colorless Phyrexian Mite artifact creature tokens with toxic 1 and "This token can't block." If X is 5 or more, destroy all other creatures." (White Sun's Twilight)

**Tree:** a clause whose last words are a quoted ability ending in its own period takes no tail (sentences.rs `suffixed`: no trailing "if", "unless", "for each", "where X is"): the Create stands alone and `If { order: Leading, cond: AmountIs { X >= 5 }, then: [Destroy …] }` follows it

**Status:** settled (b130): Oracle leaves out the sentence's period after a closing quote whose ability ended in one (`end_sentence` already reads `."` as the end), so the next word starts a new sentence. Before b130 the "If X is 5 or more" trailed the Create, so the Mites were made only when X was 5 or more and every other creature was always destroyed (1 corpus tree, and it round-tripped, because the renderer said the trailing If first). A quote with no period of its own ("with "This token can't block" if X is 5 or more") leaves the sentence open, and the tail reads as before.
