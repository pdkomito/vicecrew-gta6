# Translations

The mod shows its texts in the language the game is set to. English is written in the code; every other language is one file here.

## Fix or improve a translation

1. Open the file of the language and change what is after ` = `. The English on the left is the key: leave it as it is.
2. Run `cargo test --workspace`. The tests tell you if a text is missing or does not fit on a screen.
3. Look at the screens without the game: `cargo run --release -p vicecrew-core --example screens -- fr` writes them to `preview/fr/`.

The rules:

- Keep the marks in braces, like `{n}` or `{name}`. They become a number or a name, and can change places.
- Keep it short. A text shrinks up to a quarter to fit, and the test fails if that is not enough.
- Lines that start with `#` are comments. They say which file of the code the texts come from.
- ViceCrew and the names of the people stay the same in every language.

## Plurals

A text with `|` has one form for each kind of number, in this order:

| Languages | Forms |
| --- | --- |
| German, Spanish, Italian, Portuguese | 1 \| the rest |
| French | 0 and 1 \| the rest |
| Polish | 1 \| 2 to 4, 22 to 24... \| the rest |
| Russian | 1, 21, 31... \| 2 to 4, 22 to 24... \| the rest |
| Korean, Japanese, Chinese | a single form, with no `\|` |

## Names of the places

They are not here: the mod asks the game for them, already in the player's language.
