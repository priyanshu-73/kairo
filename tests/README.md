# tests/

Tests that span more than one module. Unit tests live next to the code (`cargo test`).

| Folder | What it will hold |
|---|---|
| `e2e-desktop/` | Scripted tasks ("open the text editor, type, save") run in Linux and Windows VMs against each provider. Measures success rate and time (M2+). |
| `fixtures/` | Saved provider responses (golden JSON) and sample screenshots for adapter tests (M2). |
| `load/` | k6 scripts that load-test the gateway (M7). |
