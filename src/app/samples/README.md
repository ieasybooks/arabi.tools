# حلقة الفجر

The three tools share an original Arabic story about a father and child reading the Qur’an after dawn prayer. The cassette, magnifier and calligraphy illustrations are inline SVGs. They contain fixed artwork only. The interface design process adapted [Unslop by Damir Sokolovsky](https://github.com/heydamir/unslop), licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).

- `fajr.mp3` is a synthetic reading made with [Piper’s Kareem medium voice](https://huggingface.co/rhasspy/piper-voices/tree/main/ar/ar_JO/kareem/medium). The five lines in `transcript.txt` follow `fajr.srt` in order. The waveform represents the same audio.
- `fajr.pdf` is a typeset page. The `page` files are prepared transcriptions of the page with a title and two paragraphs.
- `fajr.txt` and `fajr.docx` contain the unmarked story. The `shakkelha` and `catt` files contain the two models’ readings. The colored marks use a [local font](../fonts/README.md).

Opening a sample result reads these bundled files without reserving a job. Choosing the example in an input selects the matching file or inserts the story. Submitting it runs the ordinary processing flow, so new results can differ from the prepared examples.
