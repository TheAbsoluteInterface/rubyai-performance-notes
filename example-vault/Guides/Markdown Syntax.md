# Markdown Syntax

Everything below is rendered by the built-in reader.

## Inline formatting

**Bold**, *italic*, ***bold italic***, `inline code`, ==highlight==, ~~strike~~, <https://example.com>, #syntax.

## Code highlighting

```python
def fib(n: int) -> int:
    a, b = 0, 1
    for _ in range(n):
        a, b = b, a + b
    return a
```

```json
{"theme": "ember", "dither": 70, "pixel_art": true}
```

## Lists and tasks

1. First ordered item
2. Second ordered item
   - Nested bullet
   - Another nested bullet
- [ ] Open task
- [x] Finished task

## Callouts

> [!note] A note callout
> Callouts support **Markdown** inside.

> [!warning] Careful
> Warnings use crimson accents.

> [!success] Success
> Tips and successes use gold.

## Blockquotes and rules

> A plain quote — the left bar is drawn in crimson.

---

## Math and HTML

$$
E = mc^2
$$

<div>Raw HTML blocks are shown as source cards.</div>

## Tables

| Left | Center | Right |
| :--- | :---: | ---: |
| one | two | three |
| **bold** | `code` | 42 |

Back to [[Home]].
