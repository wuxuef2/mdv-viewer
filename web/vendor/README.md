# Vendored frontend dependencies

Neither file is loaded unless the page needs it. Both are gzip-compressed and
embedded in the binary with `include_str!`/`include_bytes!`; there is no npm, no
`node_modules` and no bundler.

| File | Version | Licence | Why it is vendored |
|---|---|---|---|
| `highlight.min.js.gz` | 11.9.0 | BSD-3-Clause (`highlight.LICENSE`) | Syntax colouring for code blocks and diffs. `syntect` would have added roughly 1MB to the binary; this adds 40KB and runs in the WebView we already pay for. |
| `mermaid.min.js.gz` | 12.4.0 | MIT | Diagram rendering. Injected only when a document actually contains a ```mermaid block. |

Sources:

- <https://cdnjs.cloudflare.com/ajax/libs/highlight.js/11.9.0/highlight.min.js>
- <https://cdn.jsdelivr.net/npm/mermaid@12.4.0/dist/mermaid.min.js>

To upgrade, replace the `.gz` file and keep the licence file beside it.

## What the highlight.js build contains

The cdnjs "common" build, 36 grammars:

```
bash  c  cpp  csharp  css  diff  go  graphql  ini  java  javascript  json
kotlin  less  lua  makefile  markdown  objectivec  perl  php  php-template
plaintext  python  python-repl  r  ruby  rust  scss  shell  sql  swift
typescript  vbnet  wasm  xml  yaml
```

Source files name their grammar directly (`mdv_core::code`), so a new extension
there has to pick a name from this list. Anything else renders flat, which is the
intended fallback rather than an error -- a missing grammar is not a reason to
refuse to show a file.
