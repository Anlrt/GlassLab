# Stable identity and duplicate diagnostics

Use stable IDs whenever controls can move, appear, disappear or change language.

| Identity | Example | Lifetime |
| --- | --- | --- |
| Model ID | `game.id` in `Collection<GameId>` | Owned by the application, including when filtered or off screen |
| View key | `Key::ROOT.child("recent").child(game.id)` | One presentation in a retained UI. Determines control state, focus and capture |
| Transition key | `(game.id, Part::Cover)` in `KeyedMotion` | One visual track across frames, even if its destination moves to a different group |

A game may appear in both recent and pinned lists. Use different parent keys for those controls. Give simultaneous cover animations distinct tracks too. Reuse a transition key for a single cover moving between presentations. A shared motion track does not transfer input ownership.

## Choosing a view key

- Use `Fields::id(model_id)` or `Item::new(model_id)` within a keyed parent. Give dynamic parent groups stable IDs too. Automatic form IDs follow sibling position and suit fixed layouts.
- Use `Fields::key(absolute)` or `Node::new(absolute, ...)` to retain one control when reparenting it. Only one declaration can own that absolute key in a build. Routing scopes do not namespace IDs.
- `layout::Key` hashes a path for use within the current process. Persist the original model ID. Use a consistent ID type and include an explicit namespace when mixing families of IDs.

## Checking a declaration

| Method | Duplicate handling |
| --- | --- |
| `Collection::try_set_items` | Checks the entire model, including off-screen keys |
| `Ui::try_sync` | Checks nodes in iterator order |
| `Ui::try_build` | Checks groups and controls in declaration order. Unused layout slots do not count |
| `Form::try_build`, `Form::try_measured` | Checks groups, spacers and controls. The implicit root is omitted |

All return a `Result` with `layout::DuplicateKey<K>` on the first repeated key. The error contains `key`, `first` and `second`. Each path lists zero-based sibling positions. For example, `[0, 1]` and `[2, 0, 0]` locate the second child in group zero and the first grandchild through group two's first child. Flat data uses paths like `[4]` and `[8]`.

A rejected declaration leaves the previous controls, input state and queued events available for retry. A form callback runs once and can already have applied queued edits to its bindings. Bind a draft and defer external actions until success.

```rust
use glass_lab::{layout::DuplicateKey, optics::Rect, ui::Form};

fn settings(form: &mut Form<'static>, muted: &mut bool) -> Result<bool, DuplicateKey> {
    let mut draft = *muted;
    let save = form.try_build(Rect::new(0., 0., 300., 160.), false, |fields| {
        fields.id("mute").toggle("Mute", &mut draft);
        fields.id("save").button("Save").clicked()
    })?;
    *muted = draft;
    Ok(save)
}
```

Checked methods use linear staging space at declaration time. Paths are constructed only on failure. Collections keep the validated index. Rebuild on data or layout changes and step animation separately. Trusted builders continue to reconcile controls directly and expect unique control keys. `Collection::set_items` continues to keep the first occurrence of each ID.

See [Forms](forms.md), [declarative controls](declarative.md) and [collections](collections.md).
