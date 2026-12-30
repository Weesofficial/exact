# exact: command reference

Generated from `cli/tables/operations.toml`; do not edit. `exact help <verb>` prints a verb's entry and `exact ops <verb> --json` its input and output schemas. Refusals are explained in [the diagnostic reference](../diag/REFERENCE.md).

### exact

```text
exact: Exact's one command.

Usage: exact <verb> [host] [target] [--flag]...

Verbs:
  help             Print help for exact or for one verb.
  version          Print exact's version.
  ops              Print the operation table and each operation's schemas.
  explain          List diagnostic ids or explain one.
  fix              Apply the machine-applicable fixes in a file of records.
  cache            Inspect and prune native development products.
  governs          Print the LLPs, properties, decisions and checks that govern a path.
  open             Open a URL. Start a session if needed.
  press            Press by test id.
  type             Set a field's text, as one turn.
  back             Go Back, as the platform's Back does.
  show             Read screen or node text.
  select           Select a mounted node in the development session.
  deselect         Clear the development session's selection.
  requests         List the work the app released that is not yet answered.
  answer           Answer one outstanding request with a response file or a failure.
  wait             Wait for a condition or handle.
  provenance       Look up the compiler nodes at a source place or test id.
  lookup           List the nodes on screen a source place's declaration made.
  inspect          Inspect a node's source, styles and layout.
  set-token        Set a Forma token or dial.
  set-style        Set or remove an authored style literal on an element.
  undo             Undo the session's last accepted source edit.
  reopen           Reopen a checkpoint: a fresh engine replayed to it.
  style            Print the value a style property has on a node.
  close            End the session, or close one of its hosts.
  record           Read turns or record live iOS frames.
  why              Explain a request, state, node, style or build target from its record.
  scroll           Scroll a container.
  clock            Advance the session clock.
  studio declare   Declare scenarios from a JSON file without launching them.
  studio select    Make a declared scenario live.
  studio deselect  Close a live scenario and keep its preview.
  studio input     Send an input to a live scenario, selecting it first.
  studio edit      Check one token edit and send it to every live copy.
  studio tick      Finish and start stale previews within the refresh bound.
  studio show      Read the board as the Studio interface JSON.
  checkpoint       Read the session checkpoint.
  leases           List machine leases across sessions and worktrees.
  handles          List this session's long work and its verdicts.
  test             Run Contract tests in fresh sessions.
  verify           Check hostless app facts and print a receipt.
  update           Move the app's toolchain pin to the qualified release.
  dev              Reload the app on save.
  fmt              Format a Contract source file without changing literal spelling.
  lsp              Serve Contract editors over standard input and output.
  check            Check Contract and hosts or emit editor grammars.
  setup            Check host prerequisites.
  release          Inspect, sign or stage a mobile release.
  build            Build an app.
  keys             Create a trust root and release keys.
  sign             Sign an update manifest offline.
  push             Check, stage or publish local updates.
  symbolicate      Resolve a release fault record offline against a sidecar symbol archive.
  migrate          Inspect an Exact 2 project or migrate one Contract file.
  feedback         Capture, audit, stage, and submit Authoring Diaries v2 feedback.
  module           Manage modules.

Hosts: web, ios, macos, android, linux, windows, watchos, tvos. Each verb's help names the hosts it runs on.

Flags, for every verb:
  --json    Print the result envelope as JSON.
  --strict  Count warnings: one makes the verdict `findings`.
  --help    Print the verb's help; the same as `exact help <verb>`.

Exit codes: 0 pass, 1 findings, 2 usage, 3 environment, 4 internal error.
`exact help <verb>` describes a verb; `exact ops` prints the table with its schemas.
```

The parser's refusals, for every verb: [`cli.missing-verb`](../diag/REFERENCE.md#cli.missing-verb), [`cli.unknown-verb`](../diag/REFERENCE.md#cli.unknown-verb), [`cli.host-unsupported`](../diag/REFERENCE.md#cli.host-unsupported), [`cli.unexpected-argument`](../diag/REFERENCE.md#cli.unexpected-argument), [`cli.missing-argument`](../diag/REFERENCE.md#cli.missing-argument), [`cli.unknown-flag`](../diag/REFERENCE.md#cli.unknown-flag), [`cli.argument-encoding`](../diag/REFERENCE.md#cli.argument-encoding), [`cli.argument-malformed`](../diag/REFERENCE.md#cli.argument-malformed), [`cli.output-failed`](../diag/REFERENCE.md#cli.output-failed), [`cli.internal`](../diag/REFERENCE.md#cli.internal).

### Build for the web

Run `exact --static-web build APP --out DIRECTORY` to publish a site. Add `--dev` for a development build, `--embed` for an ES module that another page mounts, or `--fragment ID` for HTML to insert in an existing page. See the [website guide](../web/AUTHORING.md) and [all build flags](../web/REFERENCE.md#build-flags).

### Agent preflight

`exact dev-preflight [workspace_root]` starts `exact-agent-mcp`, the local MCP server that checks Contract, on a directory (the current one by default). See [Check Contract over MCP](../docs/site/pages/agents.md#check-contract-over-mcp).

### Terminal apps

`exact tui dev terminal.contract app.ts` runs a terminal app with live reload, and `exact tui build terminal.contract app.ts -o my-app` writes it as one executable. Follow the [terminal guide](../docs/site/pages/platforms/terminal.md) to install `exact-tui-build`, the runner for `exact tui`. It lists the flags of [`exact tui dev`](../docs/site/pages/platforms/terminal.md#control-reloads) and [`exact tui build`](../docs/site/pages/platforms/terminal.md#package-files-and-types), and the [environment variables](../docs/site/pages/platforms/terminal.md#environment-variables).

### The Contract compiler

`contract` compiles and inspects Contract files without a host. From the root of the checkout, run `cargo run --locked -p contract -- <verb>`. `contract --help` lists every verb.

| Verb | What it does |
| --- | --- |
| `contract build <file.contract> --json` | Compiles a file and its imports and prints the diagnostics. `[]` means there are none. |
| `contract check <file.contract> [--fix]` | Compiles a file as `build` does and prints `ok` or the diagnostics as text. `--fix` applies the fixes that need no choice. |
| `contract vocab [<name>]` | Prints the [Contract lookup card](../contract/reference/CARD.md), or the entry for one function, tag, style or concept. |
| `contract fmt <file.contract> [--check]` | Formats a file in place. `--check` prints the changes instead and exits with status 1 if there are any. `contract fmt --uses <file.contract>` adds the `use` lines a file is missing. |
| `contract migrate <file.contract>` | Rewrites the Exact 2 spellings in one file in place. See [Migrate from Exact 2](../docs/site/pages/migrate.md#update-contract-files). |
| `contract forma check <app>` | Checks the app's design tokens. See [Forma's commands](../docs/site/pages/forma.md#commands). |
| `contract types <file.contract> [-o app.d.ts]` | Writes the TypeScript types of the file's data shapes. |
| `contract rust <file.contract> [-o shapes.rs] [--sources]` | Writes the Rust structs of the file's data shapes. `--sources` adds a `Sources` trait with a method for each data source of the app, and `dispatch_source`, which calls them. The crate that includes that output depends on `exact-plan`. |
| `contract symbols <file.contract>` | Prints each definition and reference in the file and its imports, with its file, line and column, as JSON. |
| `contract sources <file.contract>` | Lists the files the compiler reads, as JSON. |
| `contract why <file.contract> <name>` | Prints what a state, derive or other name reads, what reads it and which actions write it, as JSON. |
| `contract preflight <app-directory> [--target <host>]` | Checks offline that `app.json` lists each package the app uses, with the grants, configuration and permissions it needs. |
| `contract verify <file.contract>` | Checks the properties in the app’s test file during tests and generated runs. See [State properties](../docs/site/pages/testing.md#state-properties). |
| `contract test <file.test.contract>` | Prints a test file’s tests and steps as JSON for a tool to run. To run them, use [`exact test`](#test). |
| `contract previews <file.contract> [--verify]` | Lists the `preview` blocks in a file and its imports as JSON. `--verify` checks each one. See [Preview a component](../docs/site/pages/testing.md#preview-a-component). |
| `contract gallery <app> -o <directory>` | Shows components the app imports from private packages that ship a Forma design, varying one prop at a time. Writes the gallery app under `node_modules` or `target` in a directory Git ignores. |
| `contract lean <file.contract> [-o <file.lean>]` | Writes the program as a term for the Lean model of Contract in `semantics/`. |

### Verbs by section

- [Help and feedback](#help-and-feedback): [`help`](#help), [`version`](#version), [`ops`](#ops), [`explain`](#explain), [`governs`](#governs), [`feedback`](#feedback)
- [Set up and develop](#set-up-and-develop): [`setup`](#setup), [`update`](#update), [`dev`](#dev), [`module`](#module), [`migrate`](#migrate)
- [Check, format and fix](#check-format-and-fix): [`check`](#check), [`fmt`](#fmt), [`fix`](#fix), [`lsp`](#lsp)
- [Drive a session](#drive-a-session): [`open`](#open), [`press`](#press), [`type`](#type), [`back`](#back), [`scroll`](#scroll), [`clock`](#clock), [`wait`](#wait), [`show`](#show), [`close`](#close)
- [Inspect and edit](#inspect-and-edit): [`select`](#select), [`deselect`](#deselect), [`provenance`](#provenance), [`lookup`](#lookup), [`inspect`](#inspect), [`style`](#style), [`set-token`](#set-token), [`set-style`](#set-style), [`undo`](#undo)
- [Requests, records and checkpoints](#requests-records-and-checkpoints): [`requests`](#requests), [`answer`](#answer), [`record`](#record), [`why`](#why), [`checkpoint`](#checkpoint), [`reopen`](#reopen), [`leases`](#leases), [`handles`](#handles)
- [Studio scenarios](#studio-scenarios): [`studio declare`](#studio-declare), [`studio select`](#studio-select), [`studio deselect`](#studio-deselect), [`studio input`](#studio-input), [`studio edit`](#studio-edit), [`studio tick`](#studio-tick), [`studio show`](#studio-show)
- [Test and verify](#test-and-verify): [`test`](#test), [`verify`](#verify)
- [Build and release](#build-and-release): [`build`](#build), [`cache`](#cache), [`release`](#release), [`keys`](#keys), [`sign`](#sign), [`push`](#push), [`symbolicate`](#symbolicate)

## Help and feedback

### `help`

```text
exact help: Print help for exact or for one verb.

Usage: exact help [verb]

Without a target, lists every verb with its summary, the hosts and the global
flags. With a verb, prints its usage, hosts, target, flags, effects and
refusals. `exact <verb> --help` is the same.

Hosts: none; it takes no host.
Target: <verb>, optional. The verb to describe.
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "text": {
      "description": "The help page.",
      "type": "string"
    },
    "verb": {
      "description": "The verb described, or null for the list.",
      "type": [
        "string",
        "null"
      ]
    }
  },
  "required": [
    "verb",
    "text"
  ],
  "type": "object"
}
```

### `version`

```text
exact version: Print exact's version.

Usage: exact version

Prints the version of exact and of the envelope it returns, and how many verbs
and diagnostic ids it holds.

Hosts: none; it takes no host.
Target: none.
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "diagnostics": {
      "description": "The number of diagnostic ids.",
      "type": "integer"
    },
    "envelope": {
      "description": "The version of the envelope's shape.",
      "type": "integer"
    },
    "tool": {
      "const": "exact"
    },
    "verbs": {
      "type": "integer"
    },
    "version": {
      "type": "string"
    }
  },
  "required": [
    "tool",
    "version",
    "envelope",
    "verbs",
    "diagnostics"
  ],
  "type": "object"
}
```

### `ops`

```text
exact ops: Print the operation table and each operation's schemas.

Usage: exact ops [verb]

Prints every row of the operation table, or one verb's: its hosts, target,
flags, side effects, progress, cancellation and refusals, with the JSON schema
of its input and of the envelope it returns. With --json, the schemas are data
for a tool to read.

Hosts: none; it takes no host.
Target: <verb>, optional. Print only this verb's row.
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "$defs": {
    "flag": {
      "additionalProperties": false,
      "properties": {
        "help": {
          "type": "string"
        },
        "name": {
          "type": "string"
        }
      },
      "required": [
        "name",
        "help"
      ],
      "type": "object"
    }
  },
  "additionalProperties": false,
  "properties": {
    "budget": {
      "additionalProperties": false,
      "properties": {
        "help_bytes": {
          "type": "integer"
        },
        "verbs": {
          "type": "integer"
        }
      },
      "required": [
        "verbs",
        "help_bytes"
      ],
      "type": "object"
    },
    "flags": {
      "items": {
        "$ref": "#/$defs/flag"
      },
      "type": "array"
    },
    "hosts": {
      "items": {
        "type": "string"
      },
      "type": "array"
    },
    "operations": {
      "items": {
        "additionalProperties": false,
        "properties": {
          "args": {
            "items": {
              "additionalProperties": false,
              "properties": {
                "help": {
                  "type": "string"
                },
                "name": {
                  "type": "string"
                },
                "required": {
                  "type": "boolean"
                },
                "type": {
                  "enum": [
                    "string",
                    "path",
                    "integer"
                  ]
                }
              },
              "required": [
                "name",
                "type",
                "required",
                "help"
              ],
              "type": "object"
            },
            "type": "array"
          },
          "cancellation": {
            "enum": [
              "instant",
              "per-file"
            ]
          },
          "description": {
            "type": "string"
          },
          "engine": {
            "description": "With no host, it acts on the session's own engine.",
            "type": "boolean"
          },
          "flags": {
            "items": {
              "$ref": "#/$defs/flag"
            },
            "type": "array"
          },
          "hosts": {
            "items": {
              "type": "string"
            },
            "type": "array"
          },
          "input_schema": {
            "type": "object"
          },
          "output_schema": {
            "type": "object"
          },
          "progress": {
            "enum": [
              "none",
              "events"
            ]
          },
          "refusals": {
            "items": {
              "type": "string"
            },
            "type": "array"
          },
          "side_effects": {
            "items": {
              "enum": [
                "writes-files",
                "network",
                "spawns",
                "device"
              ]
            },
            "type": "array"
          },
          "summary": {
            "type": "string"
          },
          "target": {
            "anyOf": [
              {
                "type": "null"
              },
              {
                "additionalProperties": false,
                "properties": {
                  "help": {
                    "type": "string"
                  },
                  "many": {
                    "type": "boolean"
                  },
                  "name": {
                    "type": "string"
                  },
                  "required": {
                    "type": "boolean"
                  }
                },
                "required": [
                  "name",
                  "required",
                  "many",
                  "help"
                ],
                "type": "object"
              }
            ]
          },
          "verb": {
            "type": "string"
          }
        },
        "required": [
          "verb",
          "summary",
          "description",
          "hosts",
          "engine",
          "target",
          "flags",
          "args",
          "side_effects",
          "progress",
          "cancellation",
          "refusals",
          "input_schema",
          "output_schema"
        ],
        "type": "object"
      },
      "type": "array"
    },
    "refusals": {
      "items": {
        "type": "string"
      },
      "type": "array"
    }
  },
  "required": [
    "hosts",
    "flags",
    "refusals",
    "budget",
    "operations"
  ],
  "type": "object"
}
```

### `explain`

```text
exact explain: List diagnostic ids or explain one.

Usage: exact explain [id]

With no id, list all ids. For a compiler id, show its reference entry
with an example or messages when available. Other ids show the rule,
failing input, report and any automatic repair.

Hosts: none; it takes no host.
Target: <id>, optional. For example, cli.unknown-verb or type-unknown-name.
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: explain.unknown-id, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "$defs": {
    "files": {
      "items": {
        "additionalProperties": false,
        "properties": {
          "path": {
            "type": "string"
          },
          "text": {
            "type": "string"
          }
        },
        "required": [
          "path",
          "text"
        ],
        "type": "object"
      },
      "type": "array"
    }
  },
  "additionalProperties": false,
  "properties": {
    "entries": {
      "items": {
        "additionalProperties": false,
        "anyOf": [
          {
            "required": [
              "severity"
            ]
          },
          {
            "properties": {
              "layer": {
                "const": "contract"
              }
            },
            "required": [
              "doc"
            ]
          }
        ],
        "properties": {
          "class": {
            "enum": [
              "finding",
              "usage",
              "environment",
              "internal"
            ]
          },
          "doc": {
            "type": "string"
          },
          "example": {
            "$ref": "#/$defs/files"
          },
          "failing": {
            "$ref": "#/$defs/files"
          },
          "id": {
            "type": "string"
          },
          "layer": {
            "type": "string"
          },
          "messages": {
            "items": {
              "type": "string"
            },
            "type": "array"
          },
          "note": {
            "type": "string"
          },
          "record": {
            "$ref": "#/$defs/record"
          },
          "repaired": {
            "anyOf": [
              {
                "type": "null"
              },
              {
                "$ref": "#/$defs/files"
              }
            ]
          },
          "rule": {
            "type": "string"
          },
          "severity": {
            "enum": [
              "error",
              "warning"
            ]
          },
          "title": {
            "type": "string"
          }
        },
        "required": [
          "id",
          "layer",
          "class",
          "title"
        ],
        "type": "object"
      },
      "type": "array"
    }
  },
  "required": [
    "entries"
  ],
  "type": "object"
}
```

### `governs`

```text
exact governs: Print the LLPs, properties, decisions and checks that govern a path.

Usage: exact governs <path>

The LLPs whose `**Governs:**` line covers the path, nearest first, with their
properties; the LLPs cited under it; the commands that judge it; its owner. A
path nothing governs is a finding.

Hosts: none; it takes no host.
Target: <path>, required. A file or directory, read from the current directory.
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: governs.ungoverned, governs.unknown-llp, governs.malformed, governs.no-record, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "checks": {
      "items": {
        "additionalProperties": false,
        "properties": {
          "command": {
            "type": "string"
          },
          "gate": {
            "description": "Whether it runs in the 30 s gate; null when nothing records it.",
            "type": [
              "boolean",
              "null"
            ]
          },
          "judges": {
            "description": "Property ids, and copy records as `copied/<file>:<path>`.",
            "items": {
              "type": "string"
            },
            "type": "array"
          }
        },
        "required": [
          "command",
          "gate",
          "judges"
        ],
        "type": "object"
      },
      "type": "array"
    },
    "decisions": {
      "description": "Each LLP cited in the files under the path, in number order. A number with no document is a finding instead.",
      "items": {
        "additionalProperties": false,
        "properties": {
          "number": {
            "type": "string"
          },
          "sections": {
            "items": {
              "type": "string"
            },
            "type": "array"
          },
          "sites": {
            "minimum": 1,
            "type": "integer"
          },
          "status": {
            "enum": [
              "full",
              "stub"
            ]
          },
          "title": {
            "type": "string"
          }
        },
        "required": [
          "number",
          "title",
          "status",
          "sites",
          "sections"
        ],
        "type": "object"
      },
      "type": "array"
    },
    "documents": {
      "description": "The LLPs that govern it, nearest first: scope `path` (a pattern covers it, the most specific first), then `within` (a pattern lies inside it).",
      "items": {
        "additionalProperties": false,
        "properties": {
          "file": {
            "type": "string"
          },
          "number": {
            "type": "string"
          },
          "patterns": {
            "items": {
              "type": "string"
            },
            "type": "array"
          },
          "properties": {
            "items": {
              "additionalProperties": false,
              "properties": {
                "check": {
                  "description": "Null only while unmeasured.",
                  "type": [
                    "string",
                    "null"
                  ]
                },
                "id": {
                  "type": "string"
                },
                "statement": {
                  "type": "string"
                },
                "status": {
                  "enum": [
                    "holds",
                    "fails",
                    "unmeasured"
                  ]
                }
              },
              "required": [
                "id",
                "statement",
                "check",
                "status"
              ],
              "type": "object"
            },
            "type": "array"
          },
          "scope": {
            "enum": [
              "path",
              "within"
            ]
          },
          "stated": {
            "description": "Its `**Status:**` line.",
            "type": "string"
          },
          "status": {
            "enum": [
              "full",
              "stub"
            ]
          },
          "superseded_by": {
            "items": {
              "type": "string"
            },
            "type": "array"
          },
          "supersedes": {
            "items": {
              "type": "string"
            },
            "type": "array"
          },
          "title": {
            "type": "string"
          }
        },
        "required": [
          "number",
          "title",
          "file",
          "status",
          "stated",
          "scope",
          "patterns",
          "supersedes",
          "superseded_by",
          "properties"
        ],
        "type": "object"
      },
      "type": "array"
    },
    "files_from": {
      "description": "`git`: the files git tracks and the untracked files it does not ignore; `walk`: a walk, where git does not answer for the root.",
      "enum": [
        "git",
        "walk"
      ]
    },
    "files_read": {
      "description": "The files under the path read for citations.",
      "minimum": 0,
      "type": "integer"
    },
    "kind": {
      "enum": [
        "file",
        "directory",
        "absent"
      ]
    },
    "owner": {
      "description": "`map` is `absent` with no owners.toml, `malformed` when it cannot be read or does not parse, else `owners.toml` with the most specific entry covering the path (null for none).",
      "properties": {
        "entry": {
          "type": [
            "object",
            "null"
          ]
        },
        "map": {
          "enum": [
            "absent",
            "malformed",
            "owners.toml"
          ]
        }
      },
      "required": [
        "map"
      ],
      "type": "object"
    },
    "path": {
      "description": "From the repository's root, with no trailing slash; empty for the root.",
      "type": "string"
    }
  },
  "required": [
    "path",
    "kind",
    "files_read",
    "files_from",
    "documents",
    "decisions",
    "checks",
    "owner"
  ],
  "type": "object"
}
```

### `feedback`

```text
exact feedback: Capture, audit, stage, and submit Authoring Diaries v2 feedback.

Usage: exact feedback [action] [--kind <string>] [--area <string>] [--capability <string>] [--status <string>] [--code <string>] [--seam <string>] [--for <string>] [--cost-min <integer>] [--expected <string>] [--observed <string>] [--workaround <string>] [--detail <string>] [--summary <string>] [--receipt <string>] [--reason <string>] [--label <string>] [--staged <string>] [--repro-url <string>] [--repro-input <string>] [--agent <string>] [--endpoint <string>] [--id <string>] [--surface] [--include-surface] [--yes]

Record feedback locally and preview it before sending.
Actions: status, begin, note, need, checkpoint, ack, audit, preview, stage,
send, delete, ask, local, always, never, allow-source-disclosure,
disallow-source-disclosure, cohort, reset-id, clear.

`send` submits without asking. In this project, `ask` confirms each send;
`local` and `never` refuse it. If the secret scan flags a diary, confirm it
in a terminal.

Hosts: none; it takes no host.
Target: <action>, optional. Feedback subcommand (default status).
Arguments:
  --kind <string>  optional. Note kind: workaround | rough | win.
  --area <string>  optional. Feature area or checkpoint stage.
  --capability <string>  optional. Needed capability name.
  --status <string>  optional. Status: provided|by-hand|missing or smooth|rough.
  --code <string>  optional. Documented diagnostic code.
  --seam <string>  optional. Cross-product seam: snapback6 | exact3 | ibex3.
  --for <string>  optional. Blocking audit receipt id this note explains.
  --cost-min <integer>  optional. Time cost in minutes.
  --expected <string>  optional. What you expected.
  --observed <string>  optional. What happened.
  --workaround <string>  optional. What you did instead.
  --detail <string>  optional. Optional multi-line narrative detail.
  --summary <string>  optional. One factual summary line.
  --receipt <string>  optional. Command id to attach to a note, or receipt id to acknowledge.
  --reason <string>  optional. Factual reason for acknowledgement.
  --label <string>  optional. Cohort project label.
  --staged <string>  optional. Staged session id to send.
  --repro-url <string>  optional. HTTPS fixture URL for this note or submission.
  --repro-input <string>  optional. Sample input for this note, up to 4096 bytes. Redacted like detail.
  --agent <string>  optional. Caller label (e.g. agent, human, ci).
  --endpoint <string>  optional. Override collector endpoint URL.
  --id <string>  optional. Diary id for delete.
Flags:
  --surface          Attach compiler-emitted identifier-free Tier 2 structural summary.
  --include-surface  With `always`, allow unattended Tier 2 structural summary.
  --yes              Accepted for scripts. Does not override `ask` or the secret scan.
Global flags: --json, --strict, --help.
Side effects: writes-files, network.
Progress: none. Cancellation: per-file.
Refusals: feedback.audit-incomplete, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "action": {
      "type": "string"
    },
    "data": {},
    "ok": {
      "type": "boolean"
    }
  },
  "required": [
    "action",
    "ok",
    "data"
  ],
  "type": "object"
}
```

## Set up and develop

### `setup`

```text
exact setup: Check host prerequisites.

Usage: exact setup [--check]

Checks SDKs and installed hosts, including Linux and Windows presenters. Signing is unprobed.

Hosts: none; it takes no host.
Target: none.
Flags:
  --check  Verify readiness without installing packs.
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "check_only": {
      "type": "boolean"
    },
    "host": {
      "type": "string"
    },
    "scope": {
      "enum": [
        "host-prerequisites"
      ]
    },
    "targets": {
      "type": "object"
    }
  },
  "required": [
    "host",
    "check_only",
    "targets",
    "scope"
  ],
  "type": "object"
}
```

### `update`

```text
exact update: Move the app's toolchain pin to the qualified release.

Usage: exact update [--trust-root <path>] [--check] [--releases] [--all-pages]

Uses the HTTPS origin in EXACT_TOOLCHAIN_ORIGIN; for a directory, run exact-bootstrap
APP DIRECTORY CACHE --airgapped-origin -- update. Verifies the pack before changing
app.json. A check reads no pack.

Hosts: none; it takes no host.
Target: none.
Arguments:
  --trust-root <path>  optional. Root trust file or enrolled directory for read-only --releases verification.
Flags:
  --check      Report the qualified pin without changing app.json.
  --releases   With --check, verify and list the releases of the signed catalog.
  --all-pages  Walk hash-chained catalog history pages back to sequence 1 (requires --releases).
Global flags: --json, --strict, --help.
Side effects: writes-files.
Progress: none. Cancellation: per-file.
Refusals: the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "oneOf": [
    {
      "additionalProperties": false,
      "properties": {
        "commit": {
          "type": "string"
        },
        "head_age_seconds": {
          "type": "integer"
        },
        "head_age_warning": {
          "type": "boolean"
        },
        "head_future_seconds": {
          "type": "integer"
        },
        "previous": {
          "type": "string"
        },
        "sequence": {
          "type": "integer"
        },
        "status": {
          "enum": [
            "available",
            "current",
            "updated"
          ]
        },
        "toolchain": {
          "type": "string"
        }
      },
      "required": [
        "status",
        "previous",
        "toolchain",
        "commit",
        "sequence",
        "head_age_seconds",
        "head_future_seconds",
        "head_age_warning"
      ],
      "type": "object"
    },
    {
      "additionalProperties": false,
      "properties": {
        "channel": {
          "type": "string"
        },
        "domain": {
          "type": "string"
        },
        "expires_at": {
          "type": "integer"
        },
        "has_more_pages": {
          "type": "boolean"
        },
        "head_sequence": {
          "type": "integer"
        },
        "head_targets_sha256": {
          "type": "string"
        },
        "issued_at": {
          "type": "integer"
        },
        "pages_fetched": {
          "type": "integer"
        },
        "releases": {
          "items": {
            "additionalProperties": false,
            "properties": {
              "commit": {
                "type": "string"
              },
              "core_bytes": {
                "type": "integer"
              },
              "core_sha256": {
                "type": "string"
              },
              "parts": {
                "additionalProperties": {
                  "additionalProperties": false,
                  "properties": {
                    "archive_bytes": {
                      "type": "integer"
                    },
                    "sha256": {
                      "type": "string"
                    }
                  },
                  "required": [
                    "sha256",
                    "archive_bytes"
                  ],
                  "type": "object"
                },
                "type": "object"
              },
              "record_sha256": {
                "type": "string"
              },
              "sequence": {
                "type": "integer"
              },
              "signed_at": {
                "type": "integer"
              },
              "status": {
                "enum": [
                  "active",
                  "withdrawn"
                ]
              },
              "version": {
                "type": "string"
              }
            },
            "required": [
              "sequence",
              "signed_at",
              "commit",
              "status",
              "record_sha256",
              "core_sha256",
              "core_bytes",
              "parts"
            ],
            "type": "object"
          },
          "type": "array"
        },
        "root_version": {
          "type": "integer"
        },
        "target": {
          "type": "string"
        }
      },
      "required": [
        "domain",
        "channel",
        "target",
        "root_version",
        "head_sequence",
        "head_targets_sha256",
        "issued_at",
        "expires_at",
        "pages_fetched",
        "has_more_pages",
        "releases"
      ],
      "type": "object"
    }
  ]
}
```

### `dev`

```text
exact dev: Reload the app on save.

Usage: exact dev [host] [--port <integer>] [--data-dir <string>] [--preview <string>] [--sim <string>] [--device <string>] [--sign-identity <string>] [--provisioning-profile <string>]... [--bundle-id <string>] [--pick] [--phone] [--no-interactive] [--once] [--agent-input] [--lan]

w web, i Simulator, I pick, m Mac, r rebuild, l logs, a input, q quit.
Linux and Windows relaunch on save.
If both are shared, name ios or macos.

Hosts: web, ios, macos, android, linux, windows; optional (with none, serves web).
Target: none.
Arguments:
  --port <integer>  optional. Web port, 0 for any.
  --data-dir <string>  optional. Mac provider folder.
  --preview <string>  optional. Mac or Simulator preview.
  --sim <string>  optional. Simulator UDID or name.
  --device <string>  optional. iPhone UDID.
  --sign-identity <string>  optional. Certificate fingerprint.
  --provisioning-profile <string>  optional. App profile.
  --bundle-id <string>  optional. iOS app ID.
Flags:
  --pick            Pick Simulator.
  --phone           Save to iPhone over LAN.
  --no-interactive  No keys or picker.
  --once            Build only.
  --agent-input     Allow Apple input.
  --lan             Share web on trusted LAN.
Global flags: --json, --strict, --help.
Side effects: writes-files, network, spawns, device.
Progress: events. Cancellation: instant.
Refusals: dev.no-app, dev.refused, build.module-error, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "host": {
      "description": "Requested immediate launch host, or null.",
      "enum": [
        "web",
        "ios",
        "macos",
        "android",
        "linux",
        "windows",
        null
      ]
    },
    "interactive": {
      "description": "Whether interactive TTY controls were enabled.",
      "type": "boolean"
    },
    "product_path": {
      "description": "Movable Linux or Windows executable under --once.",
      "type": [
        "string",
        "null"
      ]
    },
    "rebuilds": {
      "description": "Number of builds completed.",
      "minimum": 0,
      "type": "integer"
    },
    "simulator": {
      "anyOf": [
        {
          "type": "null"
        },
        {
          "additionalProperties": false,
          "properties": {
            "name": {
              "type": "string"
            },
            "runtime": {
              "type": "string"
            },
            "udid": {
              "type": "string"
            }
          },
          "required": [
            "udid",
            "name",
            "runtime"
          ],
          "type": "object"
        }
      ]
    },
    "url": {
      "description": "Web preview URL from `EXACT_DEV_PUBLIC_URL` or the loopback default. Null when no web server starts, including under `--once`.",
      "type": [
        "string",
        "null"
      ]
    }
  },
  "required": [
    "url",
    "host",
    "rebuilds",
    "simulator",
    "interactive"
  ],
  "type": "object"
}
```

### `module`

```text
exact module: Manage modules.

Usage: exact module <action> <name> [--receipt <string>] [--app <string>]

`new NAME` adds modules/NAME and edits app.json.
`test NAME` runs Swift tests in modules/NAME/tests on Mac.
`install NAME`
Apple contacts, fit-actions, group-storage, live-text, reading-editor, reminders, scanner, window-resize
iOS alarms, face-tracking, scenes, watch-pulse
watchOS watch-workout
iOS/Android gallery
Web maps
Windows global-shortcuts, screen-capture, screenshots
Mac/Linux process
Mac desktop-accessibility, shortcut-holds, system-audio
Mac/Windows desktop-window, global-pointer, login-item, window-capture
Apple/Android documents, speech, storage
Apple/Android/web audio, camera, kv-storage, microphone, midi, speech-synthesis
Apple/web gamepad, reading-text
`inspect HOST` lists members and grants.

Hosts: none; it takes no host.
Target: <action>, required. new, install, test or inspect.
Arguments:
  <name>  required. Name or host (ios, android, macos, web).
  --receipt <string>  optional. New file for inspect's push candidate.
  --app <string>  optional. App directory.
Global flags: --json, --strict, --help.
Side effects: writes-files, spawns, network.
Progress: none. Cancellation: instant.
Refusals: check.finding, build.module-error, session.refused, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "files": {
      "items": {
        "type": "string"
      },
      "type": "array"
    },
    "link": {
      "items": {
        "type": "string"
      },
      "type": "array"
    },
    "linked_capabilities": {
      "items": {
        "type": "string"
      },
      "type": "array"
    },
    "package": {
      "type": "string"
    },
    "surface": {
      "type": "object"
    },
    "target": {
      "type": "string"
    },
    "tests": {
      "minimum": 1,
      "type": "integer"
    }
  },
  "required": [
    "files"
  ],
  "type": "object"
}
```

### `migrate`

```text
exact migrate: Inspect an Exact 2 project or migrate one Contract file.

Usage: exact migrate [path] [--from-exact2] [--write] [--stability-inventory]

Use --from-exact2 to inspect a directory, --write to rewrite one file,
or --stability-inventory for the 1.0 inventory and OS policy.

Hosts: none; it takes no host.
Target: <path>, optional. Project directory or .contract file.
Flags:
  --from-exact2          Inspect the project recursively.
  --write                Rewrite one .contract file in place.
  --stability-inventory  Print the 1.0 inventory.
Global flags: --json, --strict, --help.
Side effects: writes-files.
Progress: none. Cancellation: instant.
Refusals: check.finding, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "checklist": {
      "type": "array"
    },
    "from_exact2": {
      "type": "boolean"
    },
    "os_support_policy": {
      "type": "object"
    },
    "stability_inventory": {}
  },
  "required": [
    "from_exact2",
    "stability_inventory",
    "os_support_policy",
    "checklist"
  ],
  "type": "object"
}
```

## Check, format and fix

### `check`

```text
exact check: Check Contract and hosts or emit editor grammars.

Usage: exact check [host] [path] [--sdk <string>] [--profile <string>] [--host-pack <string>] [--jobs <integer>] [--stdin-as <string>] [--release] [--unsigned] [--stdin] [--overlays-stdin] [--grammar-textmate] [--grammar-treesitter]

Checks imports and configured hosts by default. Use --strict for preview
and --stdin with --stdin-as for editor buffers.

Hosts: web, ios, macos, android, linux, windows; optional (with none, checks Contract and configured hosts).
Target: <path>, optional. File or app folder (default app.contract).
Arguments:
  --sdk <string>  optional. iOS SDK for dataActor.
  --profile <string>  optional. Distribution profile for dataActor.
  --host-pack <string>  optional. Required host pack.
  --jobs <integer>  optional. Web thread limit including the active caller (max 8).
  --stdin-as <string>  optional. Virtual path for relative imports.
Flags:
  --release             Check release providers, streams and packaging. Compile app.ts for release.
  --unsigned            Unsigned device build.
  --stdin               Contract on stdin.
  --overlays-stdin      Read web buffers as JSON on stdin.
  --grammar-textmate    Emit TextMate grammar JSON.
  --grammar-treesitter  Emit Tree-sitter grammar.js.
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: check.finding, check.warning, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "app_groups": {
      "additionalProperties": {
        "items": {
          "type": "string"
        },
        "type": "array"
      },
      "type": "object"
    },
    "errors": {
      "minimum": 0,
      "type": "integer"
    },
    "file": {
      "type": [
        "string",
        "null"
      ]
    },
    "grammar": {},
    "highlights": {
      "description": "Tree-sitter highlights.scm.",
      "type": "string"
    },
    "holes": {
      "type": "array"
    },
    "ok": {
      "type": "boolean"
    }
  },
  "required": [
    "file",
    "ok",
    "errors",
    "holes",
    "grammar"
  ],
  "type": "object"
}
```

### `fmt`

```text
exact fmt: Format a Contract source file without changing literal spelling.

Usage: exact fmt [path] [--canonical] [--check] [--stdout]

Formats a Contract source file (default `app.contract`) using the compiler's
source-preserving formatter. Pass `--canonical` to normalize into canonical
Contract Slate v1 syntax, `--check` to exit nonzero with `fmt.unformatted` if
formatting would change the file, or `--stdout` to return formatted text.

Hosts: none; it takes no host.
Target: <path>, optional. Contract file to format (default app.contract).
Flags:
  --canonical  Normalize into canonical Contract Slate v1 syntax.
  --check      Check formatting without writing files.
  --stdout     Return formatted source in the result without writing.
Global flags: --json, --strict, --help.
Side effects: writes-files.
Progress: none. Cancellation: per-file.
Refusals: fmt.unformatted, fix.io-failed, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "changed": {
      "type": "boolean"
    },
    "file": {
      "type": "string"
    },
    "formatted": {
      "type": [
        "string",
        "null"
      ]
    }
  },
  "required": [
    "file",
    "changed",
    "formatted"
  ],
  "type": "object"
}
```

### `fix`

```text
exact fix: Apply the machine-applicable fixes in a file of records.

Usage: exact fix <records> [--dry-run]

Reads a result envelope (any `exact <verb> --json`) or a JSON array of
diagnostic records, and applies every machine-applicable edit, consequences'
included. Each file is decided on its own: replaced atomically with all its
edits, or left as it was. Every edit is listed with its outcome and reason.
Command fixes are not run; they are next commands, with their applicability.

Hosts: none; it takes no host.
Target: <records>, required. The file of records, or of an envelope, to apply (`-` reads stdin).
Flags:
  --dry-run  Rehearse every step but the rename; change no file.
Global flags: --json, --strict, --help.
Side effects: writes-files.
Progress: none. Cancellation: per-file.
Refusals: fix.records-malformed, fix.io-failed, fix.stale-revision, fix.edit-invalid, fix.not-machine-applicable, fix.unrepaired, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "$defs": {
    "fix_outcome": {
      "enum": [
        "applied",
        "would-apply",
        "skipped",
        "failed"
      ]
    },
    "fix_reason": {
      "anyOf": [
        {
          "type": "null"
        },
        {
          "additionalProperties": false,
          "properties": {
            "detail": {
              "type": "string"
            },
            "id": {
              "type": "string"
            }
          },
          "required": [
            "id",
            "detail"
          ],
          "type": "object"
        }
      ],
      "description": "Why it was skipped or failed; null when applied or it would be."
    }
  },
  "additionalProperties": false,
  "description": "`exact fix` lists every edit of every record, consequences included, as one item with one outcome: applied, would-apply, skipped or failed, with a reason that names a diagnostic id. An edit that is not machine-applicable is skipped. Each file is decided on its own, all its edits or none: one that is not a regular file (a directory, FIFO, socket, device, or nothing) is skipped without being opened, as is one with a second hard link (Unix only: on Windows the standard library does not give the count, and there is no check); one whose content is not the revision its edits name is skipped as stale; one whose edits do not fit or overlap is skipped. Otherwise the new content is written into a copy of the file, which keeps its mode (and on macOS its ACLs and extended attributes; the owner only when the process may set it), checked, and renamed over it: interrupted, the file is wholly old or wholly new. An I/O error fails the file and leaves it as it was. A dry run rehearses every step but the rename. The verdict is findings when any item is skipped or failed, or when an error record is left that no applied edit repairs.",
  "properties": {
    "counts": {
      "additionalProperties": false,
      "description": "How many items had each outcome.",
      "properties": {
        "applied": {
          "minimum": 0,
          "type": "integer"
        },
        "failed": {
          "minimum": 0,
          "type": "integer"
        },
        "skipped": {
          "minimum": 0,
          "type": "integer"
        },
        "would_apply": {
          "minimum": 0,
          "type": "integer"
        }
      },
      "required": [
        "applied",
        "would_apply",
        "skipped",
        "failed"
      ],
      "type": "object"
    },
    "dry_run": {
      "type": "boolean"
    },
    "files": {
      "description": "The items grouped by file and outcome, in order of first appearance: a file has two rows only when it holds edits that need a reader beside machine-applicable ones.",
      "items": {
        "additionalProperties": false,
        "properties": {
          "items": {
            "description": "How many items it groups.",
            "minimum": 1,
            "type": "integer"
          },
          "outcome": {
            "$ref": "#/$defs/fix_outcome"
          },
          "path": {
            "description": "The first spelling of the file among its items.",
            "type": "string"
          },
          "reason": {
            "$ref": "#/$defs/fix_reason"
          }
        },
        "required": [
          "path",
          "outcome",
          "reason",
          "items"
        ],
        "type": "object"
      },
      "type": "array"
    },
    "items": {
      "description": "One per edit of every record, consequences included: records depth first, in file order.",
      "items": {
        "additionalProperties": false,
        "properties": {
          "file": {
            "description": "The path as the edit writes it.",
            "type": "string"
          },
          "fix": {
            "description": "The fix's title.",
            "type": "string"
          },
          "outcome": {
            "$ref": "#/$defs/fix_outcome"
          },
          "reason": {
            "$ref": "#/$defs/fix_reason"
          },
          "record": {
            "description": "The id of the record whose fix it is.",
            "type": "string"
          }
        },
        "required": [
          "record",
          "fix",
          "file",
          "outcome",
          "reason"
        ],
        "type": "object"
      },
      "type": "array"
    }
  },
  "required": [
    "dry_run",
    "items",
    "files",
    "counts"
  ],
  "type": "object"
}
```

### `lsp`

```text
exact lsp: Serve Contract editors over standard input and output.

Usage: exact lsp

Speaks the Language Server Protocol. Use --json for capabilities.

Hosts: none; it takes no host.
Target: none.
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "properties": {
    "capabilities": {
      "type": "object"
    }
  },
  "required": [
    "capabilities"
  ],
  "type": "object"
}
```

## Drive a session

### `open`

```text
exact open: Open a URL. Start a session if needed.

Usage: exact open [host] <url> [--target <string>] [--handle] [--live]

Web opens the development publication. The engine starts on demand.
Later opens keep the clock.
Live checkpoints read "live". Switch clocks with exact close ios.

Hosts: web, ios; or none, for the session's engine.
Target: <url>, required. App URL, e.g. /notes/2.
Arguments:
  --target <string>  optional. Without a host, run as ios, macos, tvos, android, web, linux or windows.
Flags:
  --handle  Read the handle with exact wait.
  --live    Use device time on iOS Simulator. Disables clock, edits and replay.
Global flags: --json, --strict, --help.
Side effects: writes-files, spawns.
Progress: none. Cancellation: instant.
Refusals: session.no-app, session.refused, session.conflicting-arguments, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "$defs": {
    "released_request": {
      "additionalProperties": false,
      "properties": {
        "body": {
          "type": "string"
        },
        "forced": {
          "type": "boolean"
        },
        "method": {
          "type": "string"
        },
        "target": {
          "description": "The resource or mutation that asked.",
          "type": "string"
        },
        "ticket": {
          "minimum": 0,
          "type": "integer"
        },
        "url": {
          "type": "string"
        }
      },
      "required": [
        "ticket",
        "target",
        "method",
        "url",
        "forced",
        "body"
      ],
      "type": "object"
    }
  },
  "additionalProperties": false,
  "anyOf": [
    {
      "required": [
        "checkpoint",
        "url",
        "released",
        "cancelled"
      ]
    },
    {
      "required": [
        "handle"
      ]
    }
  ],
  "description": "Every turn the input caused was accepted: the work those turns released and the tickets they cancelled.",
  "properties": {
    "cancelled": {
      "description": "Tickets the app let go.",
      "items": {
        "type": "integer"
      },
      "type": "array"
    },
    "checkpoint": {
      "description": "`<turns>.<digest>` for `exact reopen`, or `live` on a live iOS host.",
      "type": "string"
    },
    "handle": {
      "type": "object"
    },
    "released": {
      "items": {
        "$ref": "#/$defs/released_request"
      },
      "type": "array"
    },
    "url": {
      "type": "string"
    }
  },
  "type": "object"
}
```

### `press`

```text
exact press: Press by test id.

Usage: exact press [host] <test-id> [--action <string>]

Actions keep focus. macOS refuses --action.

Hosts: web, ios, android, macos; or none, for the session's engine.
Target: <test-id>, required. The first match.
Arguments:
  --action <string>  optional. The name a screen reader speaks.
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: session.no-app, session.not-running, session.no-target, session.refused, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "$defs": {
    "released_request": {
      "additionalProperties": false,
      "properties": {
        "body": {
          "type": "string"
        },
        "forced": {
          "type": "boolean"
        },
        "method": {
          "type": "string"
        },
        "target": {
          "description": "The resource or mutation that asked.",
          "type": "string"
        },
        "ticket": {
          "minimum": 0,
          "type": "integer"
        },
        "url": {
          "type": "string"
        }
      },
      "required": [
        "ticket",
        "target",
        "method",
        "url",
        "forced",
        "body"
      ],
      "type": "object"
    }
  },
  "additionalProperties": false,
  "anyOf": [
    {
      "required": [
        "checkpoint",
        "url",
        "released",
        "cancelled"
      ]
    },
    {
      "required": [
        "package",
        "through"
      ]
    }
  ],
  "description": "Every turn the input caused was accepted: the work those turns released and the tickets they cancelled.",
  "properties": {
    "cancelled": {
      "description": "Tickets the app let go.",
      "items": {
        "type": "integer"
      },
      "type": "array"
    },
    "checkpoint": {
      "description": "`<turns>.<digest>` for `exact reopen`, or `live` on a live iOS host.",
      "type": "string"
    },
    "package": {
      "description": "On Android, the app that took the press. It has no session, so the other fields are left out.",
      "type": "string"
    },
    "released": {
      "items": {
        "$ref": "#/$defs/released_request"
      },
      "type": "array"
    },
    "through": {
      "description": "On a host: `platform`, or `engine: ` and why the input skipped the platform's own path.",
      "type": "string"
    },
    "url": {
      "type": "string"
    }
  },
  "type": "object"
}
```

### `type`

```text
exact type: Set a field's text, as one turn.

Usage: exact type [host] <test-id> <text>

Gives the field with the test id its whole new text, as typing it would.

Hosts: web, ios, macos; or none, for the session's engine.
Target: <test-id>, required. The field's test id.
Arguments:
  <text>  required. The field's new text.
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: session.no-app, session.not-running, session.no-target, session.refused, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "$defs": {
    "released_request": {
      "additionalProperties": false,
      "properties": {
        "body": {
          "type": "string"
        },
        "forced": {
          "type": "boolean"
        },
        "method": {
          "type": "string"
        },
        "target": {
          "description": "The resource or mutation that asked.",
          "type": "string"
        },
        "ticket": {
          "minimum": 0,
          "type": "integer"
        },
        "url": {
          "type": "string"
        }
      },
      "required": [
        "ticket",
        "target",
        "method",
        "url",
        "forced",
        "body"
      ],
      "type": "object"
    }
  },
  "additionalProperties": false,
  "description": "Every turn the input caused was accepted: the work those turns released and the tickets they cancelled.",
  "properties": {
    "cancelled": {
      "description": "Tickets the app let go.",
      "items": {
        "type": "integer"
      },
      "type": "array"
    },
    "checkpoint": {
      "description": "`<turns>.<digest>` for `exact reopen`, or `live` on a live iOS host.",
      "type": "string"
    },
    "released": {
      "items": {
        "$ref": "#/$defs/released_request"
      },
      "type": "array"
    },
    "through": {
      "description": "On a host: `platform`, or `engine: ` and why the input skipped the platform's own path.",
      "type": "string"
    },
    "url": {
      "type": "string"
    }
  },
  "required": [
    "checkpoint",
    "url",
    "released",
    "cancelled"
  ],
  "type": "object"
}
```

### `back`

```text
exact back: Go Back, as the platform's Back does.

Usage: exact back [host]

Runs the platform's Back from the selected visit, as one turn.

Hosts: web, ios; or none, for the session's engine.
Target: none.
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: session.no-app, session.not-running, session.refused, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "$defs": {
    "released_request": {
      "additionalProperties": false,
      "properties": {
        "body": {
          "type": "string"
        },
        "forced": {
          "type": "boolean"
        },
        "method": {
          "type": "string"
        },
        "target": {
          "description": "The resource or mutation that asked.",
          "type": "string"
        },
        "ticket": {
          "minimum": 0,
          "type": "integer"
        },
        "url": {
          "type": "string"
        }
      },
      "required": [
        "ticket",
        "target",
        "method",
        "url",
        "forced",
        "body"
      ],
      "type": "object"
    }
  },
  "additionalProperties": false,
  "description": "Every turn the input caused was accepted: the work those turns released and the tickets they cancelled.",
  "properties": {
    "cancelled": {
      "description": "Tickets the app let go.",
      "items": {
        "type": "integer"
      },
      "type": "array"
    },
    "checkpoint": {
      "description": "`<turns>.<digest>` for `exact reopen`, or `live` on a live iOS host.",
      "type": "string"
    },
    "released": {
      "items": {
        "$ref": "#/$defs/released_request"
      },
      "type": "array"
    },
    "through": {
      "description": "On a host: `platform`, or `engine: ` and why the input skipped the platform's own path.",
      "type": "string"
    },
    "url": {
      "type": "string"
    }
  },
  "required": [
    "checkpoint",
    "url",
    "released",
    "cancelled"
  ],
  "type": "object"
}
```

### `scroll`

```text
exact scroll: Scroll a container.

Usage: exact scroll [host] <test-id> [--to <string>] [--by <string>] [--drag-ms <integer>]

Set the offset. With --drag-ms, XCTest drags opposite --by on live iOS.

Hosts: web, ios; or none, for the session's engine.
Target: <test-id>, required. The scroll container test id.
Arguments:
  --to <string>  optional. start, end or px.
  --by <string>  optional. Signed logical pixels.
  --drag-ms <integer>  optional. Target drag duration.
Global flags: --json, --strict, --help.
Side effects: device, spawns, writes-files.
Progress: none. Cancellation: instant.
Refusals: session.no-app, session.not-running, session.no-target, session.conflicting-arguments, session.refused, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "$defs": {
    "released_request": {
      "additionalProperties": false,
      "properties": {
        "body": {
          "type": "string"
        },
        "forced": {
          "type": "boolean"
        },
        "method": {
          "type": "string"
        },
        "target": {
          "description": "The resource or mutation that asked.",
          "type": "string"
        },
        "ticket": {
          "minimum": 0,
          "type": "integer"
        },
        "url": {
          "type": "string"
        }
      },
      "required": [
        "ticket",
        "target",
        "method",
        "url",
        "forced",
        "body"
      ],
      "type": "object"
    }
  },
  "additionalProperties": false,
  "description": "Every turn the input caused was accepted: the work those turns released and the tickets they cancelled.",
  "properties": {
    "cancelled": {
      "description": "Tickets the app let go.",
      "items": {
        "type": "integer"
      },
      "type": "array"
    },
    "checkpoint": {
      "description": "`<turns>.<digest>` for `exact reopen`, or `live` on a live iOS host.",
      "type": "string"
    },
    "now_ms": {
      "type": "number"
    },
    "position": {
      "additionalProperties": false,
      "properties": {
        "maximum": {
          "type": "number"
        },
        "offset": {
          "type": "number"
        }
      },
      "required": [
        "offset",
        "maximum"
      ],
      "type": "object"
    },
    "released": {
      "items": {
        "$ref": "#/$defs/released_request"
      },
      "type": "array"
    },
    "through": {
      "description": "On a host: `platform`, or `engine: ` and why the input skipped the platform's own path.",
      "type": "string"
    },
    "url": {
      "type": "string"
    }
  },
  "required": [
    "checkpoint",
    "url",
    "released",
    "cancelled",
    "position"
  ],
  "type": "object"
}
```

### `clock`

```text
exact clock: Advance the session clock.

Usage: exact clock [host] <advance>

Advance by +<ms> or settle to the next deadline. Web also keeps real time. Not with ios --live.

Hosts: web, ios; or none, for the session's engine.
Target: <advance>, required. +<ms> or settle.
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: session.no-app, session.not-running, session.no-target, session.conflicting-arguments, session.refused, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "$defs": {
    "released_request": {
      "additionalProperties": false,
      "properties": {
        "body": {
          "type": "string"
        },
        "forced": {
          "type": "boolean"
        },
        "method": {
          "type": "string"
        },
        "target": {
          "description": "The resource or mutation that asked.",
          "type": "string"
        },
        "ticket": {
          "minimum": 0,
          "type": "integer"
        },
        "url": {
          "type": "string"
        }
      },
      "required": [
        "ticket",
        "target",
        "method",
        "url",
        "forced",
        "body"
      ],
      "type": "object"
    }
  },
  "additionalProperties": false,
  "description": "Every turn the input caused was accepted: the work those turns released and the tickets they cancelled.",
  "properties": {
    "cancelled": {
      "description": "Tickets the app let go.",
      "items": {
        "type": "integer"
      },
      "type": "array"
    },
    "checkpoint": {
      "description": "`<turns>.<digest>`: what `exact reopen` takes.",
      "type": "string"
    },
    "now_ms": {
      "type": "number"
    },
    "position": {
      "additionalProperties": false,
      "properties": {
        "maximum": {
          "type": "number"
        },
        "offset": {
          "type": "number"
        }
      },
      "required": [
        "offset",
        "maximum"
      ],
      "type": "object"
    },
    "released": {
      "items": {
        "$ref": "#/$defs/released_request"
      },
      "type": "array"
    },
    "through": {
      "description": "On a host: `platform`, or `engine: ` and why the input skipped the platform's own path.",
      "type": "string"
    },
    "url": {
      "type": "string"
    }
  },
  "required": [
    "checkpoint",
    "url",
    "released",
    "cancelled",
    "now_ms"
  ],
  "type": "object"
}
```

### `wait`

```text
exact wait: Wait for a condition or handle.

Usage: exact wait [host] [test-id] [--state <string>] [--shows <string>] [--settled <integer>] --within <integer> [--presented]

Check after each turn and poll on live iOS. A miss gives the last value
or stage and elapsed time. Handles return open results or verify receipts.

Hosts: web, ios; or none, for the session's engine.
Target: <test-id>, optional. Handle, test id, or revision.
Arguments:
  --state <string>  optional. Boolean Contract expression.
  --shows <string>  optional. A text the node shows.
  --settled <integer>  optional. A ticket, answered or cancelled.
  --within <integer>  required. The bound, in milliseconds.
Flags:
  --presented  Wait for presentation (default latest revision).
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: session.no-app, session.not-running, session.conflicting-arguments, session.wait-missed, session.refused, verify.false, verify.incomplete, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "$defs": {
    "claim": {
      "additionalProperties": false,
      "properties": {
        "assumes": {
          "items": {
            "type": "string"
          },
          "type": "array"
        },
        "counterexample": {
          "$ref": "#/$defs/counterexample"
        },
        "detail": {
          "type": "string"
        },
        "evidence": {
          "$ref": "#/$defs/evidence"
        },
        "fact": {
          "enum": [
            "no-runtime-error",
            "termination",
            "urls",
            "reachability",
            "controls",
            "requests",
            "single-results"
          ]
        },
        "obligation": {
          "description": "What would decide an unknown fact.",
          "type": "string"
        },
        "reason": {
          "description": "Why the analysis cannot prove the fact, which no edit of the app can change.",
          "type": "string"
        },
        "verdict": {
          "enum": [
            "held",
            "false",
            "unknown",
            "not-proven"
          ]
        }
      },
      "required": [
        "fact",
        "verdict",
        "detail",
        "assumes"
      ],
      "type": "object"
    },
    "counterexample": {
      "additionalProperties": false,
      "properties": {
        "checkpoint": {
          "type": "string"
        },
        "inputs": {
          "description": "From launch, as the session's record names them.",
          "items": {
            "type": "string"
          },
          "type": "array"
        },
        "test_contract": {
          "description": "A failing Contract test replayed by the session.",
          "type": "string"
        }
      },
      "required": [
        "inputs",
        "checkpoint"
      ],
      "type": "object"
    },
    "evidence": {
      "additionalProperties": false,
      "properties": {
        "kind": {
          "enum": [
            "proved",
            "checked",
            "exhaustive",
            "tested"
          ]
        },
        "walk": {
          "description": "The bound and what the walk reached and held fixed.",
          "type": "object"
        }
      },
      "required": [
        "kind",
        "walk"
      ],
      "type": "object"
    },
    "property": {
      "additionalProperties": false,
      "properties": {
        "assumes": {
          "items": {
            "type": "string"
          },
          "type": "array"
        },
        "counterexample": {
          "$ref": "#/$defs/counterexample"
        },
        "detail": {
          "type": "string"
        },
        "evidence": {
          "$ref": "#/$defs/evidence"
        },
        "fact": {
          "description": "The authored test name, or the name of a check such as `native-calls`.",
          "type": "string"
        },
        "obligation": {
          "type": "string"
        },
        "reason": {
          "type": "string"
        },
        "verdict": {
          "enum": [
            "held",
            "false",
            "unknown",
            "not-proven"
          ]
        }
      },
      "required": [
        "fact",
        "verdict",
        "detail",
        "assumes"
      ],
      "type": "object"
    },
    "verification_receipt": {
      "additionalProperties": false,
      "description": "One claim per fact, with its verdict and evidence.",
      "properties": {
        "app": {
          "type": "string"
        },
        "claims": {
          "items": {
            "$ref": "#/$defs/claim"
          },
          "type": "array"
        },
        "coverage": {
          "description": "`incomplete` when a claim is unknown. A claim that is not proven leaves it `complete`.",
          "enum": [
            "complete",
            "incomplete"
          ]
        },
        "execution": {
          "description": "Whether any claim was falsified.",
          "enum": [
            "zero-defects",
            "failed"
          ]
        },
        "platform": {
          "description": "The platform that --target names.",
          "type": "string"
        },
        "properties": {
          "items": {
            "$ref": "#/$defs/property"
          },
          "type": "array"
        },
        "scope": {
          "enum": [
            "hostless"
          ]
        },
        "verdict": {
          "description": "The verdict is `verified (hostless)` only when execution is zero-defects and coverage is complete. Otherwise it is `incomplete` or `not verified`. It ends with the number of claims for each outcome.",
          "type": "string"
        },
        "world": {
          "items": {
            "type": "string"
          },
          "type": "array"
        }
      },
      "required": [
        "app",
        "scope",
        "execution",
        "coverage",
        "verdict",
        "world",
        "claims"
      ],
      "type": "object"
    }
  },
  "anyOf": [
    {
      "additionalProperties": false,
      "properties": {
        "checkpoint": {
          "type": "string"
        },
        "held": {
          "description": "What satisfied the condition.",
          "type": "string"
        }
      },
      "required": [
        "checkpoint",
        "held"
      ],
      "type": "object"
    },
    {
      "additionalProperties": false,
      "properties": {
        "cancelled": {
          "type": "array"
        },
        "checkpoint": {
          "type": "string"
        },
        "released": {
          "type": "array"
        },
        "url": {
          "type": "string"
        }
      },
      "required": [
        "checkpoint",
        "url",
        "released",
        "cancelled"
      ],
      "type": "object"
    },
    {
      "$ref": "#/$defs/verification_receipt"
    }
  ]
}
```

### `show`

```text
exact show: Read screen or node text.

Usage: exact show [host] [test-id]

Read text and field values in tree order across the screen or under a test id. Include any selection.

Hosts: web, ios, macos; or none, for the session's engine.
Target: <test-id>, optional. The node's test id.
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: session.no-app, session.not-running, session.no-target, session.refused, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "checkpoint": {
      "description": "`<turns>.<digest>` for `exact reopen`, or `live` on a live iOS host.",
      "type": "string"
    },
    "selection": {
      "type": "object"
    },
    "target": {
      "type": "string"
    },
    "texts": {
      "items": {
        "type": "string"
      },
      "type": "array"
    }
  },
  "required": [
    "checkpoint",
    "target",
    "texts"
  ],
  "type": "object"
}
```

### `close`

```text
exact close: End the session, or close one of its hosts.

Usage: exact close [host] [device]

Shared apps stay open (i or m to reconnect). Other hosts restart on use.
Omit the host to close all and remove the
session socket and directory. Origin collections wait up to 10 s for writes.
Each refused, unconfirmed or unanswered edit yields a finding. An unanswered
edit may still have been saved.

Hosts: web, ios, macos; or none, for the session's engine.
Target: <device>, optional. One device, such as ios#2.
Global flags: --json, --strict, --help.
Side effects: writes-files, device.
Progress: none. Cancellation: instant.
Refusals: session.conflicting-arguments, session.no-app, session.not-running, session.refused, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "closed": {
      "description": "The hosts that released their resources. Includes `engine` only when the session closes a running engine.",
      "items": {
        "type": "string"
      },
      "type": "array"
    },
    "session": {
      "description": "`closed`: its socket and directory are gone, and a session verb is refused until `exact open`.",
      "enum": [
        "closed",
        "running"
      ]
    },
    "unsaved": {
      "description": "Edits the app took that its origin collection did not save as the session ended: refused, unconfirmed or unanswered; 0 for an app without one and for a host's close. Over 0 is a finding.",
      "minimum": 0,
      "type": "integer"
    }
  },
  "required": [
    "closed",
    "session",
    "unsaved"
  ],
  "type": "object"
}
```

## Inspect and edit

### `select`

```text
exact select: Select a mounted node in the development session.

Usage: exact select [host] [test-id-or-node] [--point <string>]

Give a test id, a current node number as "node <n>", or --point x,y in web viewport
pixels. A missing or ambiguous target is refused. The answer carries the node,
authored range, source revision and presented revision.

Hosts: web; or none, for the session's engine.
Target: <test-id-or-node>, optional. The mounted node's test id or node number.
Arguments:
  --point <string>  optional. Web viewport coordinates x,y in CSS pixels.
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: session.no-app, session.not-running, session.no-target, session.refused, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "checkpoint": {
      "type": "string"
    },
    "selection": {
      "additionalProperties": false,
      "properties": {
        "node": {
          "additionalProperties": false,
          "properties": {
            "keys": {
              "items": {
                "type": "string"
              },
              "type": "array"
            },
            "node": {
              "minimum": 0,
              "type": "integer"
            },
            "site": {
              "minimum": 0,
              "type": "integer"
            },
            "test_id": {
              "type": [
                "string",
                "null"
              ]
            },
            "use_id": {
              "description": "The compiled caller of a shared declaration.",
              "minimum": 0,
              "type": "integer"
            }
          },
          "required": [
            "site",
            "keys",
            "node",
            "test_id"
          ],
          "type": "object"
        },
        "place": {
          "additionalProperties": false,
          "properties": {
            "end": {
              "minimum": 0,
              "type": "integer"
            },
            "file": {
              "type": "string"
            },
            "start": {
              "minimum": 0,
              "type": "integer"
            }
          },
          "required": [
            "file",
            "start",
            "end"
          ],
          "type": "object"
        },
        "presented_revision": {
          "minimum": 0,
          "type": "integer"
        },
        "source_revision": {
          "type": "string"
        }
      },
      "required": [
        "node",
        "place",
        "source_revision",
        "presented_revision"
      ],
      "type": "object"
    }
  },
  "required": [
    "checkpoint",
    "selection"
  ],
  "type": "object"
}
```

### `deselect`

```text
exact deselect: Clear the development session's selection.

Usage: exact deselect [host]

Clear the working selection on this host.

Hosts: web; or none, for the session's engine.
Target: none.
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: session.no-app, session.not-running, session.refused, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "checkpoint": {
      "type": "string"
    },
    "selection": {
      "additionalProperties": false,
      "properties": {
        "reason": {
          "const": "unselected"
        }
      },
      "required": [
        "reason"
      ],
      "type": "object"
    }
  },
  "required": [
    "checkpoint",
    "selection"
  ],
  "type": "object"
}
```

### `provenance`

```text
exact provenance: Look up the compiler nodes at a source place or test id.

Usage: exact provenance [host] [place-or-test-id]

A file:line:col answers the smallest declarations containing the position,
including every copy expanded at the same source range. A rendered test id answers
the plan node that produced it. Repeated instances of one plan node share its number.
A place producing nothing is refused as session.no-target. With no target, read the selected declaration.

Hosts: web, ios; or none, for the session's engine.
Target: <place-or-test-id>, optional. A file:line:col or test id.
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: session.no-app, session.not-running, session.no-target, session.refused, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "checkpoint": {
      "type": "string"
    },
    "nodes": {
      "items": {
        "additionalProperties": false,
        "properties": {
          "node": {
            "type": "integer"
          },
          "place": {
            "additionalProperties": false,
            "properties": {
              "col": {
                "type": "integer"
              },
              "end": {
                "type": "integer"
              },
              "end_col": {
                "type": "integer"
              },
              "end_line": {
                "type": "integer"
              },
              "file": {
                "type": "string"
              },
              "line": {
                "type": "integer"
              },
              "start": {
                "type": "integer"
              }
            },
            "required": [
              "file",
              "start",
              "end",
              "line",
              "col",
              "end_line",
              "end_col"
            ],
            "type": "object"
          }
        },
        "required": [
          "node",
          "place"
        ],
        "type": "object"
      },
      "type": "array"
    },
    "subject": {
      "type": "string"
    }
  },
  "required": [
    "checkpoint",
    "subject",
    "nodes"
  ],
  "type": "object"
}
```

### `lookup`

```text
exact lookup: List the nodes on screen a source place's declaration made.

Usage: exact lookup [host] <place>

The inverse of inspect. A place selects declarations as provenance does; each
node presented now that they made is listed with its plan site and row keys.
A place that is no declaration is refused; one with no node mounted answers none.
On the web, reopen after changing the source before looking up a place.

Hosts: web, ios; or none, for the session's engine.
Target: <place>, required. A file:line:col or file:line.
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: session.no-app, session.not-running, session.no-target, session.refused, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "checkpoint": {
      "type": "string"
    },
    "declaration": {
      "description": "The declaration's file, byte range, and line and column at both ends.",
      "type": "object"
    },
    "nodes": {
      "items": {
        "additionalProperties": false,
        "properties": {
          "keys": {
            "description": "Row keys, outermost first; null where the host carries none.",
            "items": {
              "type": "string"
            },
            "type": [
              "array",
              "null"
            ]
          },
          "node": {
            "description": "The engine's node number; null on the web.",
            "type": [
              "integer",
              "null"
            ]
          },
          "site": {
            "type": "integer"
          },
          "test_id": {
            "type": [
              "string",
              "null"
            ]
          },
          "use_id": {
            "description": "The compiled component use that mounted the node, when present.",
            "type": "integer"
          }
        },
        "required": [
          "site",
          "keys",
          "node",
          "test_id"
        ],
        "type": "object"
      },
      "type": "array"
    },
    "sites": {
      "description": "The plan sites the declaration made.",
      "items": {
        "type": "integer"
      },
      "type": "array"
    },
    "subject": {
      "type": "string"
    }
  },
  "required": [
    "checkpoint",
    "subject",
    "declaration",
    "sites",
    "nodes"
  ],
  "type": "object"
}
```

### `inspect`

```text
exact inspect: Inspect a node's source, styles and layout.

Usage: exact inspect [host] [test-id] [--text-lines]

Show the declaring component, inlined calls (inner first), shared use site,
style tokens, and the value and origin of text_color and row_gap.
Use the held selection or give an id (required on iOS and macOS).

Hosts: web, ios, macos; or none, for the session's engine.
Target: <test-id>, optional. The node's test id.
Flags:
  --text-lines  Add subtree boxes and line advances in CSS px (web).
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: session.no-app, session.not-running, session.no-target, session.refused, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "chain": {
      "description": "Inlined calls from the node outwards, ending at the enclosing shared definition or app.",
      "items": {
        "additionalProperties": false,
        "properties": {
          "col": {
            "type": "integer"
          },
          "component": {
            "type": "string"
          },
          "end_col": {
            "type": "integer"
          },
          "file": {
            "type": "string"
          },
          "line": {
            "type": "integer"
          }
        },
        "required": [
          "component",
          "file",
          "line",
          "col",
          "end_col"
        ],
        "type": "object"
      },
      "type": "array"
    },
    "checkpoint": {
      "description": "`<turns>.<digest>` for `exact reopen`, or `live` on a live iOS host.",
      "type": "string"
    },
    "component": {
      "description": "The component that declares the node.",
      "type": "string"
    },
    "file": {
      "type": "string"
    },
    "geometry": {
      "description": "With --text-lines only. Physical viewport CSS pixels after scrolling, before clipping. Pending means the presentation or fonts are unsettled. Inspecting a target on the engine or iOS reports unsupported.",
      "oneOf": [
        {
          "additionalProperties": false,
          "properties": {
            "reason": {
              "type": "string"
            },
            "status": {
              "enum": [
                "pending",
                "unsupported"
              ]
            }
          },
          "required": [
            "status",
            "reason"
          ],
          "type": "object"
        },
        {
          "additionalProperties": false,
          "properties": {
            "nodes": {
              "items": {
                "additionalProperties": false,
                "properties": {
                  "box": {
                    "additionalProperties": false,
                    "properties": {
                      "bottom": {
                        "type": "number"
                      },
                      "left": {
                        "type": "number"
                      },
                      "right": {
                        "type": "number"
                      },
                      "top": {
                        "type": "number"
                      }
                    },
                    "required": [
                      "left",
                      "top",
                      "right",
                      "bottom"
                    ],
                    "type": "object"
                  },
                  "node": {
                    "description": "Mounted node number in this presentation.",
                    "type": "integer"
                  },
                  "test_id": {
                    "type": [
                      "string",
                      "null"
                    ]
                  },
                  "text": {
                    "description": "Direct text only. Advances include preserved spaces and exclude ink overhangs. Equal edges mark a blank line.",
                    "oneOf": [
                      {
                        "additionalProperties": false,
                        "properties": {
                          "kind": {
                            "const": "advance"
                          },
                          "lines": {
                            "items": {
                              "additionalProperties": false,
                              "properties": {
                                "ascent": {
                                  "type": "number"
                                },
                                "baseline": {
                                  "description": "Alphabetic baseline y.",
                                  "type": "number"
                                },
                                "descent": {
                                  "type": "number"
                                },
                                "left": {
                                  "type": "number"
                                },
                                "right": {
                                  "type": "number"
                                }
                              },
                              "required": [
                                "left",
                                "right",
                                "baseline",
                                "ascent",
                                "descent"
                              ],
                              "type": "object"
                            },
                            "type": "array"
                          }
                        },
                        "required": [
                          "kind",
                          "lines"
                        ],
                        "type": "object"
                      },
                      {
                        "additionalProperties": false,
                        "properties": {
                          "kind": {
                            "const": "protected"
                          }
                        },
                        "required": [
                          "kind"
                        ],
                        "type": "object"
                      },
                      {
                        "additionalProperties": false,
                        "properties": {
                          "kind": {
                            "const": "unsupported"
                          },
                          "reason": {
                            "type": "string"
                          }
                        },
                        "required": [
                          "kind",
                          "reason"
                        ],
                        "type": "object"
                      }
                    ]
                  }
                },
                "required": [
                  "node",
                  "test_id"
                ],
                "type": "object"
              },
              "type": "array"
            },
            "presented": {
              "type": "integer"
            },
            "status": {
              "const": "ready"
            }
          },
          "required": [
            "status",
            "presented",
            "nodes"
          ],
          "type": "object"
        }
      ]
    },
    "instance": {
      "additionalProperties": false,
      "description": "Where the inspected instance of a compiled component is used.",
      "properties": {
        "col": {
          "type": "integer"
        },
        "end": {
          "type": "integer"
        },
        "end_col": {
          "type": "integer"
        },
        "end_line": {
          "type": "integer"
        },
        "file": {
          "type": "string"
        },
        "line": {
          "type": "integer"
        },
        "start": {
          "type": "integer"
        }
      },
      "required": [
        "file",
        "start",
        "end",
        "line",
        "col",
        "end_line",
        "end_col"
      ],
      "type": "object"
    },
    "place": {
      "additionalProperties": false,
      "properties": {
        "col": {
          "type": "integer"
        },
        "end": {
          "type": "integer"
        },
        "end_col": {
          "type": "integer"
        },
        "end_line": {
          "type": "integer"
        },
        "file": {
          "type": "string"
        },
        "line": {
          "type": "integer"
        },
        "start": {
          "type": "integer"
        }
      },
      "required": [
        "file",
        "start",
        "end",
        "line",
        "col",
        "end_line",
        "end_col"
      ],
      "type": "object"
    },
    "presentation": {
      "additionalProperties": false,
      "description": "Grouped row, header or list layout, its presenter and the first incompatible declaration.",
      "properties": {
        "accessibility_size": {
          "type": "boolean"
        },
        "disclosure": {
          "enum": [
            "automatic",
            "authored",
            "none"
          ]
        },
        "incompatible": {
          "additionalProperties": false,
          "properties": {
            "child": {
              "type": "string"
            },
            "col": {
              "type": "integer"
            },
            "file": {
              "type": "string"
            },
            "line": {
              "type": "integer"
            }
          },
          "required": [
            "child",
            "file",
            "line",
            "col"
          ],
          "type": "object"
        },
        "labels": {
          "type": "integer"
        },
        "layout": {
          "enum": [
            "value-row",
            "navigation-bar",
            "inset-grouped compact",
            "grouped compact",
            "plain readable",
            "custom"
          ]
        },
        "presenter": {
          "type": "string"
        },
        "reason": {
          "type": "string"
        }
      },
      "required": [
        "layout",
        "presenter",
        "reason"
      ],
      "type": "object"
    },
    "styles": {
      "items": {
        "additionalProperties": false,
        "properties": {
          "origin": {
            "additionalProperties": false,
            "properties": {
              "kind": {
                "enum": [
                  "token",
                  "literal",
                  "rule"
                ],
                "type": "string"
              },
              "name": {
                "type": "string"
              },
              "place": {
                "properties": {
                  "col": {
                    "type": "integer"
                  },
                  "end_col": {
                    "type": "integer"
                  },
                  "file": {
                    "type": "string"
                  },
                  "line": {
                    "type": "integer"
                  }
                },
                "type": [
                  "object",
                  "null"
                ]
              }
            },
            "required": [
              "kind",
              "place"
            ],
            "type": "object"
          },
          "property": {
            "type": "string"
          },
          "value": {
            "type": [
              "string",
              "null"
            ]
          }
        },
        "required": [
          "property",
          "value",
          "origin"
        ],
        "type": "object"
      },
      "type": "array"
    },
    "target": {
      "type": "string"
    },
    "text": {
      "description": "The declaration's source text.",
      "type": "string"
    },
    "tokens": {
      "items": {
        "additionalProperties": false,
        "properties": {
          "property": {
            "type": "string"
          },
          "token": {
            "type": "string"
          }
        },
        "required": [
          "property",
          "token"
        ],
        "type": "object"
      },
      "type": "array"
    }
  },
  "required": [
    "checkpoint",
    "target",
    "file",
    "text",
    "tokens",
    "component",
    "chain",
    "place",
    "styles"
  ],
  "type": "object"
}
```

### `style`

```text
exact style: Print the value a style property has on a node.

Usage: exact style [host] [test-id] <property>

The resolved value and source chain for any schema style property. Reading moves no checkpoint. Use --property with no target to read the selected node.

Hosts: web, ios; or none, for the session's engine.
Target: <test-id>, optional. The node's test id.
Arguments:
  <property>  required. A schema style property.
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: session.no-app, session.not-running, session.no-target, session.refused, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "chain": {
      "type": "array"
    },
    "checkpoint": {
      "description": "`<turns>.<digest>` for `exact reopen`, or `live` on a live iOS host.",
      "type": "string"
    },
    "origin": {
      "type": "object"
    },
    "property": {
      "type": "string"
    },
    "target": {
      "type": "string"
    },
    "value": {
      "type": "string"
    }
  },
  "required": [
    "checkpoint",
    "target",
    "property",
    "value"
  ],
  "type": "object"
}
```

### `set-token`

```text
exact set-token: Set a Forma token or dial.

Usage: exact set-token [host] <token> --value <string> [--in <string>] [--step <string>]

Checks and writes the declaration's value. On web, --in supplies a missing
numeric dial range with the first authored value. --step adds its step.
An existing range and step are retained. Prints the changed lines.

Hosts: web, ios; or none, for the session's engine.
Target: <token>, required. The token or dial name, such as accent.
Arguments:
  --value <string>  required. Its new value.
  --in <string>  optional. The closed range, low..high.
  --step <string>  optional. A positive increment of the dial's kind, with --in.
Global flags: --json, --strict, --help.
Side effects: writes-files.
Progress: none. Cancellation: instant.
Refusals: session.no-app, session.not-running, session.refused, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "applied": {
      "description": "On a host: how its app took the edit.",
      "enum": [
        "kept",
        "replayed",
        "reopen"
      ]
    },
    "checkpoint": {
      "description": "`<turns>.<digest>`: what `exact reopen` takes.",
      "type": "string"
    },
    "design": {
      "description": "The revision the host accepted.",
      "type": "string"
    },
    "diff": {
      "items": {
        "type": "string"
      },
      "type": "array"
    },
    "edit": {
      "description": "The accepted edit's id.",
      "type": "string"
    }
  },
  "required": [
    "checkpoint",
    "diff",
    "edit"
  ],
  "type": "object"
}
```

### `set-style`

```text
exact set-style: Set or remove an authored style literal on an element.

Usage: exact set-style [host] [test-id] --property <string> [--value <string>] [--expect <string>] [--remove]

Name an element by literal test id or omit it to edit the held selection. Use
one of --value and --remove. A value replaces or adds a property, or replaces
a compiled use's literal argument, including testId. --expect checks the
present spelling. Removal deletes an authored, unbound attribute. The compiler
checks the edit and prints its changed lines.

Hosts: web, ios; or none, for the session's engine.
Target: <test-id>, optional. The test id the element writes. Omit to edit the held selection.
Arguments:
  --property <string>  required. A style property, such as gap.
  --value <string>  optional. A literal of its type, such as 16 or 20px.
  --expect <string>  optional. The literal's present spelling; any other refuses.
Flags:
  --remove  Delete the authored property.
Global flags: --json, --strict, --help.
Side effects: writes-files.
Progress: none. Cancellation: instant.
Refusals: session.no-app, session.not-running, session.no-target, session.no-selection, session.expectation, session.refused, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "applied": {
      "description": "How the engine or host took the edit.",
      "enum": [
        "kept",
        "replayed",
        "reopen"
      ]
    },
    "checkpoint": {
      "description": "`<turns>.<digest>`: what `exact reopen` takes.",
      "type": "string"
    },
    "diff": {
      "items": {
        "type": "string"
      },
      "type": "array"
    },
    "edit": {
      "description": "The accepted edit's id.",
      "type": "string"
    },
    "place": {
      "additionalProperties": false,
      "properties": {
        "end": {
          "minimum": 0,
          "type": "integer"
        },
        "file": {
          "type": "string"
        },
        "start": {
          "minimum": 0,
          "type": "integer"
        },
        "was": {
          "type": "string"
        }
      },
      "required": [
        "file",
        "start",
        "end",
        "was"
      ],
      "type": "object"
    }
  },
  "required": [
    "checkpoint",
    "diff",
    "applied",
    "edit",
    "place"
  ],
  "type": "object"
}
```

### `undo`

```text
exact undo: Undo the session's last accepted source edit.

Usage: exact undo [host] [--expect <string>]

Restores the bytes the last accepted edit replaced, through the same checked
writer, and presents the result. --expect names the edit to undo and refuses
if another edit was accepted after it. An undone edit cannot be undone again;
make the edit again to restore it. Prints the changed lines.

Hosts: web; or none, for the session's engine.
Target: none.
Arguments:
  --expect <string>  optional. The edit id to undo, from the edit's answer.
Global flags: --json, --strict, --help.
Side effects: writes-files.
Progress: none. Cancellation: instant.
Refusals: session.no-app, session.not-running, session.nothing-to-undo, session.expectation, session.source-moved, session.refused, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "applied": {
      "description": "How the engine or host took the edit.",
      "enum": [
        "kept",
        "replayed",
        "reopen"
      ]
    },
    "checkpoint": {
      "description": "`<turns>.<digest>`: what `exact reopen` takes.",
      "type": "string"
    },
    "diff": {
      "items": {
        "type": "string"
      },
      "type": "array"
    },
    "edit": {
      "description": "The accepted edit's id.",
      "type": "string"
    },
    "place": {
      "additionalProperties": false,
      "properties": {
        "end": {
          "minimum": 0,
          "type": "integer"
        },
        "file": {
          "type": "string"
        },
        "start": {
          "minimum": 0,
          "type": "integer"
        },
        "was": {
          "type": "string"
        }
      },
      "required": [
        "file",
        "start",
        "end",
        "was"
      ],
      "type": "object"
    },
    "undid": {
      "description": "The id of the edit taken back.",
      "type": "string"
    }
  },
  "required": [
    "checkpoint",
    "diff",
    "applied",
    "edit",
    "undid",
    "place"
  ],
  "type": "object"
}
```

## Requests, records and checkpoints

### `requests`

```text
exact requests: List the work the app released that is not yet answered.

Usage: exact requests [host]

Each request the session holds, by ticket; one from app.ts has its call's. None
is sent: `exact answer` replies to each. Then each app call, settled or not.

Hosts: web, ios, macos; or none, for the session's engine.
Target: none.
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: session.no-app, session.not-running, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "$defs": {
    "app_call": {
      "additionalProperties": false,
      "properties": {
        "args": {
          "description": "The arguments, as JSON.",
          "type": "string"
        },
        "settled": {
          "description": "`outstanding`, `answered`, `failed: <message>`, `refused: <cause>` or `cancelled`.",
          "type": "string"
        },
        "source": {
          "description": "The app source's name.",
          "type": "string"
        },
        "target": {
          "description": "The resource or mutation that asked.",
          "type": "string"
        },
        "ticket": {
          "minimum": 0,
          "type": "integer"
        }
      },
      "required": [
        "ticket",
        "target",
        "source",
        "args",
        "settled"
      ],
      "type": "object"
    },
    "released_request": {
      "additionalProperties": false,
      "properties": {
        "body": {
          "type": "string"
        },
        "forced": {
          "type": "boolean"
        },
        "method": {
          "type": "string"
        },
        "target": {
          "description": "The resource or mutation that asked.",
          "type": "string"
        },
        "ticket": {
          "minimum": 0,
          "type": "integer"
        },
        "url": {
          "type": "string"
        }
      },
      "required": [
        "ticket",
        "target",
        "method",
        "url",
        "forced",
        "body"
      ],
      "type": "object"
    }
  },
  "additionalProperties": false,
  "properties": {
    "calls": {
      "items": {
        "$ref": "#/$defs/app_call"
      },
      "type": "array"
    },
    "checkpoint": {
      "description": "`<turns>.<digest>` for `exact reopen`, or `live` on a live iOS host.",
      "type": "string"
    },
    "outstanding": {
      "items": {
        "$ref": "#/$defs/released_request"
      },
      "type": "array"
    }
  },
  "required": [
    "checkpoint",
    "outstanding",
    "calls"
  ],
  "type": "object"
}
```

### `answer`

```text
exact answer: Answer one outstanding request with a response file or a failure.

Usage: exact answer [host] <ticket> [--body <path>] [--status <integer>] [--failed <string>]

Delivers the response file (HTTP 200 by default) or a failure to the named ticket.
Reports settlement, including any reply or commit refusal.

Hosts: web, ios; or none, for the session's engine.
Target: <ticket>, required. The request's ticket, from `exact requests`.
Arguments:
  --body <path>  optional. The response's body.
  --status <integer>  optional. The response's status.
  --failed <string>  optional. Why the request failed.
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: session.no-app, session.not-running, session.conflicting-arguments, session.refused, session.stale-generation, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "$defs": {
    "released_request": {
      "additionalProperties": false,
      "properties": {
        "body": {
          "type": "string"
        },
        "forced": {
          "type": "boolean"
        },
        "method": {
          "type": "string"
        },
        "target": {
          "description": "The resource or mutation that asked.",
          "type": "string"
        },
        "ticket": {
          "minimum": 0,
          "type": "integer"
        },
        "url": {
          "type": "string"
        }
      },
      "required": [
        "ticket",
        "target",
        "method",
        "url",
        "forced",
        "body"
      ],
      "type": "object"
    }
  },
  "additionalProperties": false,
  "description": "The delivered reply and the work it released and cancelled.",
  "properties": {
    "cancelled": {
      "description": "Tickets the app let go.",
      "items": {
        "type": "integer"
      },
      "type": "array"
    },
    "checkpoint": {
      "description": "`<turns>.<digest>` for `exact reopen`, or `live` on a live iOS host.",
      "type": "string"
    },
    "commit": {
      "additionalProperties": false,
      "description": "A spent reply was refused as invalid or its commit was refused.",
      "properties": {
        "cause": {
          "type": "string"
        },
        "verdict": {
          "enum": [
            "CommitRefused",
            "ReplyRefused"
          ],
          "type": "string"
        }
      },
      "required": [
        "verdict"
      ],
      "type": "object"
    },
    "released": {
      "items": {
        "$ref": "#/$defs/released_request"
      },
      "type": "array"
    },
    "url": {
      "type": "string"
    }
  },
  "required": [
    "checkpoint",
    "url",
    "released",
    "cancelled"
  ],
  "type": "object"
}
```

### `record`

```text
exact record: Read turns or record live iOS frames.

Usage: exact record [host] [checkpoint-or-span] [--frames <string>] [--scroll <string>] [--since]

Read the last turn or a checkpoint's turn. After open ios / --live, use
record ios <span> --frames start, then --frames stop --json. A gap over
1.5 times the display link budget is late. scroll_late_share covers only
drag and deceleration intervals.

Hosts: ios; or none, for the session's engine.
Target: <checkpoint-or-span>, optional. Checkpoint or span name.
Arguments:
  --frames <string>  optional. start or stop on live iOS.
  --scroll <string>  optional. Scroll test id to track from start.
Flags:
  --since  Print turns after the checkpoint.
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: session.no-app, session.not-running, session.unknown-checkpoint, session.conflicting-arguments, session.refused, session.no-target, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "anyOf": [
    {
      "required": [
        "checkpoint",
        "session",
        "text",
        "turns"
      ]
    },
    {
      "properties": {
        "recording": {
          "const": true
        }
      },
      "required": [
        "checkpoint",
        "span",
        "recording"
      ]
    },
    {
      "required": [
        "checkpoint",
        "span",
        "duration_ms",
        "observer_ms",
        "worst_ms",
        "late_share",
        "scroll",
        "scroll_frames",
        "scroll_worst_ms",
        "scroll_late_share",
        "frames"
      ]
    }
  ],
  "properties": {
    "checkpoint": {
      "description": "A replay checkpoint or live.",
      "type": "string"
    },
    "duration_ms": {
      "type": "number"
    },
    "frames": {
      "items": {
        "additionalProperties": false,
        "properties": {
          "decelerating": {
            "type": "boolean"
          },
          "dragging": {
            "type": "boolean"
          },
          "duration_ms": {
            "type": "number"
          },
          "hitch_ms": {
            "type": "number"
          },
          "offset": {
            "type": [
              "number",
              "null"
            ]
          },
          "target_ms": {
            "type": "number"
          },
          "timestamp_ms": {
            "type": "number"
          }
        },
        "required": [
          "timestamp_ms",
          "target_ms",
          "duration_ms",
          "hitch_ms",
          "offset",
          "dragging",
          "decelerating"
        ],
        "type": "object"
      },
      "type": "array"
    },
    "late_share": {
      "maximum": 1,
      "minimum": 0,
      "type": "number"
    },
    "observer_ms": {
      "type": "number"
    },
    "recording": {
      "type": "boolean"
    },
    "scroll": {
      "type": [
        "string",
        "null"
      ]
    },
    "scroll_frames": {
      "type": "integer"
    },
    "scroll_late_share": {
      "type": [
        "number",
        "null"
      ]
    },
    "scroll_worst_ms": {
      "type": [
        "number",
        "null"
      ]
    },
    "session": {
      "description": "The session's name, which qualifies its tickets.",
      "type": "string"
    },
    "span": {
      "type": "string"
    },
    "text": {
      "description": "The turns as lines, as printed.",
      "type": "string"
    },
    "turns": {
      "items": {
        "description": "One turn: input, handler, writes, issued, cancelled, completed, commit, url, revisions.",
        "type": "object"
      },
      "type": "array"
    },
    "worst_ms": {
      "type": "number"
    }
  },
  "type": "object"
}
```

### `why`

```text
exact why: Explain a request, state, node, style or build target from its record.

Usage: exact why [host] <subject> [<property>]

Read a causal record or a node’s style origin chain. `<host>/publication` reads a session build's key, ranges and step reuse. `macos/publication` explains the last dev host build. `<host>/platform` lists undecided platform conditions. `./output` or an absolute path reads a receipt. Reads change no publication or checkpoint.

Hosts: web, ios; or none, for the session's engine.
Target: <subject>, required. A ticket, state path, test id, `node <n>`, `<host>/publication`, `<host>/platform` or `./output`.
Arguments:
  <property>  optional. A style property to explain on this node.
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: session.no-app, session.not-running, session.why-unanswered, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "checkpoint": {
      "description": "`<turns>.<digest>` for `exact reopen`, or `live` on a live iOS host.",
      "type": "string"
    },
    "session": {
      "type": "string"
    },
    "subject": {
      "type": "string"
    },
    "text": {
      "description": "The answer as lines, as printed.",
      "type": "string"
    },
    "why": {
      "description": "`request`, `state`, `node`, `absent`, `style`, `build` or `platform`, with its causal record.",
      "properties": {
        "absent": {
          "properties": {
            "declarations": {
              "items": {
                "properties": {
                  "caller": {
                    "additionalProperties": false,
                    "description": "The caller's authored byte range in its public source file.",
                    "properties": {
                      "end": {
                        "minimum": 0,
                        "type": "integer"
                      },
                      "file": {
                        "type": "string"
                      },
                      "start": {
                        "minimum": 0,
                        "type": "integer"
                      }
                    },
                    "required": [
                      "file",
                      "start",
                      "end"
                    ],
                    "type": "object"
                  },
                  "use_id": {
                    "minimum": 0,
                    "type": "integer"
                  }
                },
                "type": "object"
              },
              "type": "array"
            }
          },
          "type": "object"
        }
      },
      "type": "object"
    }
  },
  "required": [
    "subject",
    "text",
    "why"
  ],
  "type": "object"
}
```

### `checkpoint`

```text
exact checkpoint: Read the session checkpoint.

Usage: exact checkpoint

Read the journal position without moving it.

Hosts: none; it takes no host.
Target: none.
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: session.no-app, session.not-running, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "checkpoint": {
      "type": "string"
    }
  },
  "required": [
    "checkpoint"
  ],
  "type": "object"
}
```

### `reopen`

```text
exact reopen: Reopen a checkpoint: a fresh engine replayed to it.

Usage: exact reopen [host] <checkpoint>

Builds the app's engine again and replays the session's journal to the
checkpoint. It stands only if the replay gives the same turn records; the
session then continues from there.

Hosts: web, ios; or none, for the session's engine.
Target: <checkpoint>, required. A replayable checkpoint id.
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: session.no-app, session.not-running, session.unknown-checkpoint, session.not-reproduced, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "checkpoint": {
      "description": "`<turns>.<digest>`: what `exact reopen` takes.",
      "type": "string"
    },
    "text_verified": {
      "description": "Whether scoped replay verified any recorded text at this checkpoint.",
      "type": "boolean"
    },
    "url": {
      "type": "string"
    }
  },
  "required": [
    "checkpoint",
    "url"
  ],
  "type": "object"
}
```

### `leases`

```text
exact leases: List machine leases across sessions and worktrees.

Usage: exact leases

Read every resource, holder session and app, taken time, expiry and holder liveness. A dead holder stays visible until the next claim reclaims its lease.

Hosts: none; it takes no host.
Target: none.
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: session.refused, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "leases": {
      "items": {
        "type": "object"
      },
      "type": "array"
    }
  },
  "required": [
    "leases"
  ],
  "type": "object"
}
```

### `handles`

```text
exact handles: List this session's long work and its verdicts.

Usage: exact handles

List handles with kind, host, URL, start time, state, named stage and stage elapsed time. Finished handles retain the blocking operation's result or refusal. Reading moves no checkpoint.

Hosts: none; it takes no host.
Target: none.
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: session.no-app, session.not-running, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "checkpoint": {
      "type": "string"
    },
    "handles": {
      "items": {
        "type": "object"
      },
      "type": "array"
    }
  },
  "required": [
    "checkpoint",
    "handles"
  ],
  "type": "object"
}
```

## Studio scenarios

### `studio declare`

```text
exact studio declare: Declare scenarios from a JSON file without launching them.

Usage: exact studio declare <scenarios> [--live <integer>] [--refreshes <integer>]

Declare scenarios from a JSON file without launching them.

Hosts: none; it takes no host.
Target: <scenarios>, required. Scenarios.
Arguments:
  --live <integer>  optional. Live.
  --refreshes <integer>  optional. Refreshes.
Global flags: --json, --strict, --help.
Side effects: writes-files, spawns.
Progress: none. Cancellation: per-file.
Refusals: session.no-app, session.not-running, session.conflicting-arguments, studio.unknown, studio.declared, studio.no-host, studio.live-bound, studio.not-reproduced, studio.edit, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "checkpoint": {
      "type": "string"
    },
    "said": {
      "type": "object"
    }
  },
  "required": [
    "checkpoint",
    "said"
  ],
  "type": "object"
}
```

### `studio select`

```text
exact studio select: Make a declared scenario live.

Usage: exact studio select <scenario>

Make a declared scenario live.

Hosts: none; it takes no host.
Target: <scenario>, required. Scenario.
Global flags: --json, --strict, --help.
Side effects: writes-files, spawns.
Progress: none. Cancellation: per-file.
Refusals: session.no-app, session.not-running, session.conflicting-arguments, studio.unknown, studio.declared, studio.no-host, studio.live-bound, studio.not-reproduced, studio.edit, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "checkpoint": {
      "type": "string"
    },
    "said": {
      "type": "object"
    }
  },
  "required": [
    "checkpoint",
    "said"
  ],
  "type": "object"
}
```

### `studio deselect`

```text
exact studio deselect: Close a live scenario and keep its preview.

Usage: exact studio deselect <scenario>

Close a live scenario and keep its preview.

Hosts: none; it takes no host.
Target: <scenario>, required. Scenario.
Global flags: --json, --strict, --help.
Side effects: writes-files, spawns.
Progress: none. Cancellation: per-file.
Refusals: session.no-app, session.not-running, session.conflicting-arguments, studio.unknown, studio.declared, studio.no-host, studio.live-bound, studio.not-reproduced, studio.edit, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "checkpoint": {
      "type": "string"
    },
    "said": {
      "type": "object"
    }
  },
  "required": [
    "checkpoint",
    "said"
  ],
  "type": "object"
}
```

### `studio input`

```text
exact studio input: Send an input to a live scenario, selecting it first.

Usage: exact studio input <scenario> <input> [<id>] [--text <string>]

Send an input to a live scenario, selecting it first.

Hosts: none; it takes no host.
Target: <scenario>, required. Scenario.
Arguments:
  <input>  required. Input.
  <id>  optional. Id.
  --text <string>  optional. Text.
Global flags: --json, --strict, --help.
Side effects: writes-files, spawns.
Progress: none. Cancellation: per-file.
Refusals: session.no-app, session.not-running, session.conflicting-arguments, studio.unknown, studio.declared, studio.no-host, studio.live-bound, studio.not-reproduced, studio.edit, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "checkpoint": {
      "type": "string"
    },
    "said": {
      "type": "object"
    }
  },
  "required": [
    "checkpoint",
    "said"
  ],
  "type": "object"
}
```

### `studio edit`

```text
exact studio edit: Check one token edit and send it to every live copy.

Usage: exact studio edit <token> <value>

Check one token edit and send it to every live copy.

Hosts: none; it takes no host.
Target: <token>, required. Token.
Arguments:
  <value>  required. Value.
Global flags: --json, --strict, --help.
Side effects: writes-files, spawns.
Progress: none. Cancellation: per-file.
Refusals: session.no-app, session.not-running, session.conflicting-arguments, studio.unknown, studio.declared, studio.no-host, studio.live-bound, studio.not-reproduced, studio.edit, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "checkpoint": {
      "type": "string"
    },
    "said": {
      "type": "object"
    }
  },
  "required": [
    "checkpoint",
    "said"
  ],
  "type": "object"
}
```

### `studio tick`

```text
exact studio tick: Finish and start stale previews within the refresh bound.

Usage: exact studio tick [--wait <integer>]

Finish and start stale previews within the refresh bound.

Hosts: none; it takes no host.
Target: none.
Arguments:
  --wait <integer>  optional. Wait.
Global flags: --json, --strict, --help.
Side effects: writes-files, spawns.
Progress: none. Cancellation: per-file.
Refusals: session.no-app, session.not-running, session.conflicting-arguments, studio.unknown, studio.declared, studio.no-host, studio.live-bound, studio.not-reproduced, studio.edit, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "checkpoint": {
      "type": "string"
    },
    "said": {
      "type": "object"
    }
  },
  "required": [
    "checkpoint",
    "said"
  ],
  "type": "object"
}
```

### `studio show`

```text
exact studio show: Read the board as the Studio interface JSON.

Usage: exact studio show

Read the board as the Studio interface JSON.

Hosts: none; it takes no host.
Target: none.
Global flags: --json, --strict, --help.
Side effects: writes-files, spawns.
Progress: none. Cancellation: per-file.
Refusals: session.no-app, session.not-running, session.conflicting-arguments, studio.unknown, studio.declared, studio.no-host, studio.live-bound, studio.not-reproduced, studio.edit, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "checkpoint": {
      "type": "string"
    },
    "said": {
      "type": "object"
    }
  },
  "required": [
    "checkpoint",
    "said"
  ],
  "type": "object"
}
```

## Test and verify

### `test`

```text
exact test: Run Contract tests in fresh sessions.

Usage: exact test [host] [file]... [--target <string>]...

iOS needs a Mac with Xcode.

Hosts: web, ios, windows; optional (with none, runs hostless).
Target: <file>, optional. Test or component files or folders (default app.test.contract).
Arguments:
  --target <string>  optional. Hostless. Repeat for ios, macos, tvos, android, web, linux or windows.
Global flags: --json, --strict, --help.
Side effects: writes-files, spawns.
Progress: none. Cancellation: instant.
Refusals: check.finding, session.no-app, session.refused, verify.false, verify.incomplete, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "tests": {
      "items": {
        "additionalProperties": false,
        "properties": {
          "carrier_asks": {
            "type": "integer"
          },
          "checkpoint": {
            "type": [
              "string",
              "null"
            ]
          },
          "failures": {
            "items": {
              "type": "string"
            },
            "type": "array"
          },
          "file": {
            "type": "string"
          },
          "held_sends": {
            "additionalProperties": {
              "additionalProperties": {
                "type": "integer"
              },
              "type": "object"
            },
            "description": "Pending reply counts by clock settle line and mutation slot.",
            "type": "object"
          },
          "injected": {
            "items": {
              "type": "object"
            },
            "type": "array"
          },
          "inputs": {
            "items": {
              "type": "string"
            },
            "type": "array"
          },
          "name": {
            "type": "string"
          },
          "platform": {
            "description": "The platform that --target names.",
            "type": "string"
          },
          "unknown": {
            "description": "Why the test could not run.",
            "type": "string"
          }
        },
        "required": [
          "file",
          "name",
          "failures",
          "injected",
          "carrier_asks",
          "inputs",
          "checkpoint"
        ],
        "type": "object"
      },
      "type": "array"
    }
  },
  "required": [
    "tests"
  ],
  "type": "object"
}
```

### `verify`

```text
exact verify: Check hostless app facts and print a receipt.

Usage: exact verify [folder] [--depth <integer>] [--states <integer>] [--merge <string>] [--target <string>] [--handle]

Stops this app's previous walk and waits for a verdict.
Checks errors, controls, reachability, URLs and reply order.
Exhaustive walks keep every path. In app.test.contract use
`expect request`, `expect no requests` or `expect fetch "prefix" [method M]`
with `times == N` or `has header "name"`. Failures replay in fresh sessions.

Hosts: none; it takes no host.
Target: <folder>, optional. App folder (default .).
Arguments:
  --depth <integer>  optional. Max inputs after open (default 6).
  --states <integer>  optional. Max states (default 400).
  --merge <string>  optional. key (default), exact-state or path.
  --target <string>  optional. Run as ios, macos, tvos, android, web, linux or windows.
Flags:
  --handle  Return a handle now. Get the verdict with exact wait.
Global flags: --json, --strict, --help.
Side effects: writes-files, spawns.
Progress: events. Cancellation: instant.
Refusals: check.finding, session.no-app, session.not-running, session.refused, verify.false, verify.incomplete, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "$defs": {
    "claim": {
      "additionalProperties": false,
      "properties": {
        "assumes": {
          "items": {
            "type": "string"
          },
          "type": "array"
        },
        "counterexample": {
          "$ref": "#/$defs/counterexample"
        },
        "detail": {
          "type": "string"
        },
        "evidence": {
          "$ref": "#/$defs/evidence"
        },
        "fact": {
          "enum": [
            "no-runtime-error",
            "termination",
            "urls",
            "reachability",
            "controls",
            "requests",
            "single-results"
          ]
        },
        "obligation": {
          "description": "What would decide an unknown fact.",
          "type": "string"
        },
        "reason": {
          "description": "Why the analysis cannot prove the fact, which no edit of the app can change.",
          "type": "string"
        },
        "verdict": {
          "enum": [
            "held",
            "false",
            "unknown",
            "not-proven"
          ]
        }
      },
      "required": [
        "fact",
        "verdict",
        "detail",
        "assumes"
      ],
      "type": "object"
    },
    "counterexample": {
      "additionalProperties": false,
      "properties": {
        "checkpoint": {
          "type": "string"
        },
        "inputs": {
          "description": "From launch, as the session's record names them.",
          "items": {
            "type": "string"
          },
          "type": "array"
        },
        "test_contract": {
          "description": "A failing Contract test replayed by the session.",
          "type": "string"
        }
      },
      "required": [
        "inputs",
        "checkpoint"
      ],
      "type": "object"
    },
    "evidence": {
      "additionalProperties": false,
      "properties": {
        "kind": {
          "enum": [
            "proved",
            "checked",
            "exhaustive",
            "tested"
          ]
        },
        "walk": {
          "description": "The bound and what the walk reached and held fixed.",
          "type": "object"
        }
      },
      "required": [
        "kind",
        "walk"
      ],
      "type": "object"
    },
    "property": {
      "additionalProperties": false,
      "properties": {
        "assumes": {
          "items": {
            "type": "string"
          },
          "type": "array"
        },
        "counterexample": {
          "$ref": "#/$defs/counterexample"
        },
        "detail": {
          "type": "string"
        },
        "evidence": {
          "$ref": "#/$defs/evidence"
        },
        "fact": {
          "description": "The authored test name, or the name of a check such as `native-calls`.",
          "type": "string"
        },
        "obligation": {
          "type": "string"
        },
        "reason": {
          "type": "string"
        },
        "verdict": {
          "enum": [
            "held",
            "false",
            "unknown",
            "not-proven"
          ]
        }
      },
      "required": [
        "fact",
        "verdict",
        "detail",
        "assumes"
      ],
      "type": "object"
    },
    "verification_receipt": {
      "additionalProperties": false,
      "description": "One claim per fact, with its verdict and evidence.",
      "properties": {
        "app": {
          "type": "string"
        },
        "claims": {
          "items": {
            "$ref": "#/$defs/claim"
          },
          "type": "array"
        },
        "coverage": {
          "description": "`incomplete` when a claim is unknown. A claim that is not proven leaves it `complete`.",
          "enum": [
            "complete",
            "incomplete"
          ]
        },
        "execution": {
          "description": "Whether any claim was falsified.",
          "enum": [
            "zero-defects",
            "failed"
          ]
        },
        "platform": {
          "description": "The platform that --target names.",
          "type": "string"
        },
        "properties": {
          "items": {
            "$ref": "#/$defs/property"
          },
          "type": "array"
        },
        "scope": {
          "enum": [
            "hostless"
          ]
        },
        "verdict": {
          "description": "The verdict is `verified (hostless)` only when execution is zero-defects and coverage is complete. Otherwise it is `incomplete` or `not verified`. It ends with the number of claims for each outcome.",
          "type": "string"
        },
        "world": {
          "items": {
            "type": "string"
          },
          "type": "array"
        }
      },
      "required": [
        "app",
        "scope",
        "execution",
        "coverage",
        "verdict",
        "world",
        "claims"
      ],
      "type": "object"
    }
  },
  "anyOf": [
    {
      "$ref": "#/$defs/verification_receipt"
    },
    {
      "additionalProperties": false,
      "properties": {
        "checkpoint": {
          "description": "The walk leaves the session at this checkpoint.",
          "type": "string"
        },
        "handle": {
          "type": "object"
        }
      },
      "required": [
        "checkpoint",
        "handle"
      ],
      "type": "object"
    }
  ]
}
```

## Build and release

### `build`

```text
exact build: Build an app.

Usage: exact build [host] [--abis <string>] [--store-input <string>] [--expect <string>] [--profile <string>] [--sdk <string>] [--out <string>] [--host-pack <string>] [--bundle-id <string>] [--version <string>] [--build-number <string>] [--notary-key <string>] [--notary-key-id <string>] [--notary-issuer <string>] [--notary-profile <string>] [--sign-identity <string>] [--installer-identity <string>] [--provisioning-profile <string>]... [--device <string>] [--release] [--plan] [--unsigned] [--link-resources] [--allow-unpinned-host-pack] [--export-host-pack] [--dmg]

Mobile stores need --release, --store-input, --expect and a fresh --out.
Linux builds a GTK 4 app, Windows a folder. Releases add an unsigned
.deb (with --version) or zip. Share IPAs and APKs with --profile app-drop.

Hosts: web, ios, android, macos, windows, linux; optional (with none, builds for the web).
Target: none.
Arguments:
  --abis <string>  optional. Android ABIs, comma-separated.
  --store-input <string>  optional. Play module or App Store archive.
  --expect <string>  optional. Approved input.json SHA-256.
  --profile <string>  optional. app-store, play, enterprise, app-drop or direct.
  --sdk <string>  optional. iOS device or simulator (dataActor default).
  --out <string>  optional. Output directory.
  --host-pack <string>  optional. Trusted native host pack.
  --bundle-id <string>  optional. CFBundleIdentifier.
  --version <string>  optional. Debian version or CFBundleShortVersionString.
  --build-number <string>  optional. Linux number or CFBundleVersion.
  --notary-key <string>  optional. Developer ID only. App Store Connect .p8 (EXACT_NOTARY_KEY).
  --notary-key-id <string>  optional. EXACT_NOTARY_KEY_ID.
  --notary-issuer <string>  optional. Team issuer UUID (EXACT_NOTARY_ISSUER).
  --notary-profile <string>  optional. Mac Keychain profile.
  --sign-identity <string>  optional. Mac identity or iOS certificate fingerprint.
  --installer-identity <string>  optional. Mac App Store package signer.
  --provisioning-profile <string>  optional. One per iOS bundle or one for a Mac release.
  --device <string>  optional. iPhone UDID.
Flags:
  --release                   Release build.
  --plan                      Blockers and source errors.
  --unsigned                  Unsigned .app.
  --link-resources            Relink Android pack resources on Windows.
  --allow-unpinned-host-pack  Allow other iOS commits. Check ABI and digest.
  --export-host-pack          Export Mac Core and manifest.
  --dmg                       Mac release disk image.
Global flags: --json, --strict, --help.
Side effects: writes-files, network, spawns.
Progress: events. Cancellation: per-file.
Refusals: build.release-requires-catalogue-link, build.android-refused, build.module-error, build.entitlements-conflict, build.producer-unavailable, build.signing-unavailable, build.host-unavailable, build.stamp-refused, check.finding, check.warning, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "app_groups": {
      "additionalProperties": {
        "items": {
          "type": "string"
        },
        "type": "array"
      },
      "type": "object"
    },
    "archive": {
      "type": "string"
    },
    "blockers": {
      "items": {
        "type": "string"
      },
      "type": "array"
    },
    "build_mode": {
      "type": [
        "string",
        "null"
      ]
    },
    "build_record_path": {
      "type": [
        "string",
        "null"
      ]
    },
    "bundle": {
      "type": [
        "string",
        "null"
      ]
    },
    "cohort_path": {
      "type": [
        "string",
        "null"
      ]
    },
    "compiler_work": {
      "type": [
        "string",
        "null"
      ]
    },
    "debian_package": {
      "type": [
        "string",
        "null"
      ]
    },
    "distributable": {
      "type": [
        "boolean",
        "null"
      ]
    },
    "dmg": {
      "type": [
        "string",
        "null"
      ]
    },
    "dmg_bytes": {
      "type": [
        "integer",
        "null"
      ]
    },
    "dsym_archive": {
      "type": [
        "string",
        "null"
      ]
    },
    "entitlements": {
      "type": [
        "string",
        "null"
      ]
    },
    "entitlements_path": {
      "type": [
        "string",
        "null"
      ]
    },
    "flavor": {
      "enum": [
        "development",
        "release"
      ]
    },
    "format": {
      "enum": [
        "apk",
        "aab",
        "ipa"
      ]
    },
    "grants": {
      "type": "array"
    },
    "hardened_runtime": {
      "type": [
        "boolean",
        "null"
      ]
    },
    "host": {
      "type": [
        "object",
        "null"
      ]
    },
    "ipa": {
      "type": [
        "string",
        "null"
      ]
    },
    "largest_page": {
      "additionalProperties": false,
      "properties": {
        "compressed": {
          "type": "integer"
        },
        "file": {
          "type": "string"
        },
        "raw": {
          "type": "integer"
        }
      },
      "required": [
        "file",
        "raw",
        "compressed"
      ],
      "type": "object"
    },
    "macos_host_pack": {
      "type": [
        "string",
        "null"
      ]
    },
    "module_link": {
      "type": "boolean"
    },
    "native_reasons": {
      "type": "array"
    },
    "notarized": {
      "type": "boolean"
    },
    "permits_native_code_ota": {
      "type": "boolean"
    },
    "pkg": {
      "type": "string"
    },
    "plan_digest": {
      "type": [
        "string",
        "null"
      ]
    },
    "privacy_manifest": {
      "type": [
        "string",
        "null"
      ]
    },
    "product_path": {
      "type": [
        "string",
        "null"
      ]
    },
    "profile": {
      "type": "string"
    },
    "release": {
      "type": "boolean"
    },
    "route_loading": {
      "type": "object"
    },
    "sdk": {
      "enum": [
        "device",
        "simulator",
        null
      ]
    },
    "signed": {
      "type": [
        "boolean",
        "null"
      ]
    },
    "signing": {
      "enum": [
        "local-test",
        "keystore"
      ]
    },
    "stampable": {
      "type": [
        "boolean",
        "null"
      ]
    },
    "state": {
      "enum": [
        "blocked",
        "prepared",
        "exported"
      ]
    },
    "steps": {
      "type": "array"
    },
    "store": {
      "type": "object"
    },
    "symbol_archive": {
      "type": [
        "string",
        "null"
      ]
    },
    "target": {
      "type": "string"
    },
    "unpinned_host_pack": {
      "type": [
        "boolean",
        "null"
      ]
    }
  },
  "required": [
    "target",
    "release",
    "profile",
    "build_mode",
    "permits_native_code_ota",
    "privacy_manifest",
    "symbol_archive"
  ],
  "type": "object"
}
```

### `cache`

```text
exact cache: Inspect and prune native development products.

Usage: exact cache [action]

Stats reports stored products and bytes. Verify checks each digest. Prune
removes all stored products. Compiler workspaces and app bundles remain.
Set EXACT_CACHE_TRACE=1 when building. Why shows the most recent traced lookup.

Hosts: none; it takes no host.
Target: <action>, optional. stats (default), why, verify or prune.
Global flags: --json, --strict, --help.
Side effects: writes-files.
Progress: none. Cancellation: per-file.
Refusals: the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "bytes": {
      "type": "integer"
    },
    "invalid": {
      "type": [
        "integer",
        "null"
      ]
    },
    "last_trace": {
      "type": [
        "string",
        "null"
      ]
    },
    "products": {
      "type": "integer"
    }
  },
  "required": [
    "products",
    "bytes",
    "invalid"
  ],
  "type": "object"
}
```

### `release`

```text
exact release: Inspect, sign or stage a mobile release.

Usage: exact release <host> [--store-input <string>] [--eas <string>] [--from-export <string>] [--expect <string>] [--out <string>] [--version <string>] [--build-number <string>]

Offline. Omit --out to inspect. Choose --store-input to sign
or --from-export with --eas to reuse an export.

Hosts: ios, android; it needs one.
Target: none.
Arguments:
  --store-input <string>  optional. Worker directory.
  --eas <string>  optional. EAS Submit destination JSON.
  --from-export <string>  optional. Signed export directory.
  --expect <string>  optional. Approved SHA-256 of input.json or receipt.json.
  --out <string>  optional. New output directory.
  --version <string>  optional. Require this version.
  --build-number <string>  optional. Require this build number.
Global flags: --json, --strict, --help.
Side effects: writes-files, spawns.
Progress: events. Cancellation: per-file.
Refusals: build.producer-unavailable, check.finding, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "build_mode": {
      "type": "string"
    },
    "bundle": {
      "type": [
        "string",
        "null"
      ]
    },
    "format": {
      "enum": [
        "ipa",
        "aab"
      ]
    },
    "permits_native_code_ota": {
      "type": "boolean"
    },
    "plan_digest": {
      "type": [
        "string",
        "null"
      ]
    },
    "privacy_manifest": {
      "type": "null"
    },
    "profile": {
      "enum": [
        "app-store",
        "play"
      ]
    },
    "release": {
      "type": "boolean"
    },
    "signed": {
      "type": "boolean"
    },
    "state": {
      "enum": [
        "inspection",
        "exported",
        "handoff"
      ]
    },
    "store": {
      "type": "object"
    },
    "symbol_archive": {
      "type": [
        "string",
        "null"
      ]
    },
    "target": {
      "enum": [
        "ios",
        "android"
      ]
    }
  },
  "required": [
    "target",
    "profile",
    "state",
    "signed",
    "store"
  ],
  "type": "object"
}
```

### `keys`

```text
exact keys: Create a trust root and release keys.

Usage: exact keys <config> --out <string>

Keep keys private outside the app. Back up root.pk8 offline. Ship only delivery.json.

Hosts: none; it takes no host.
Target: <config>, required. Bootstrap JSON without root_text or root_version.
Arguments:
  --out <string>  required. New folder for unencrypted keys.
Global flags: --json, --strict, --help.
Side effects: writes-files.
Progress: none. Cancellation: per-file.
Refusals: sign.refused, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "bootstrap": {
      "type": "string"
    }
  },
  "required": [
    "bootstrap"
  ],
  "type": "object"
}
```

### `sign`

```text
exact sign: Sign an update manifest offline.

Usage: exact sign <manifest> --keys <string> --bootstrap <path> --sha256 <string> --sequence <integer> --commit <string>

Verify, reserve the sequence and write update.json beside the manifest.

Hosts: none; it takes no host.
Target: <manifest>, required. Unsigned manifest.json.
Arguments:
  --keys <string>  required. Release folder from exact keys.
  --bootstrap <path>  required. Bundled delivery.json.
  --sha256 <string>  required. Approved SHA-256 in lowercase hex.
  --sequence <integer>  required. Higher than the last signed sequence.
  --commit <string>  required. Source revision.
Global flags: --json, --strict, --help.
Side effects: writes-files.
Progress: none. Cancellation: per-file.
Refusals: sign.refused, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "sequence": {
      "type": "integer"
    },
    "update": {
      "type": "string"
    }
  },
  "required": [
    "update",
    "sequence"
  ],
  "type": "object"
}
```

### `push`

```text
exact push: Check, stage or publish local updates.

Usage: exact push [host] [--against <string>] [--keys <string>] [--sequence <integer>] [--commit <string>] [--set <path>] [--ios-build <string>] [--fleet-sha256 <string>] [--profile <string>] [--bootstrap <path>] [--recovery <path>] [--candidate <path>] [--expect <string>] [--out <string>] [--check] [--publish] [--stage]

Use --against to build and sign a Mac update from source. Mobile decoding stays pending.

Hosts: macos; optional (with none, uses app.json or prepared files).
Target: none.
Arguments:
  --against <string>  optional. Shipped .app or its delivery.json.
  --keys <string>  optional. Release keys folder.
  --sequence <integer>  optional. Next sequence.
  --commit <string>  optional. Source revision.
  --set <path>  optional. Release set JSON.
  --ios-build <string>  optional. Check expressions and selected styles for RECORD_SHA256:EXECUTABLE.
  --fleet-sha256 <string>  optional. Require the entire pinned fleet.
  --profile <string>  optional. Policy check or direct for Mac.
  --bootstrap <path>  optional. Binary delivery.json.
  --recovery <path>  optional. Prior state, modules or update.json.
  --candidate <path>  optional. New state, modules, manifest or update.json.
  --expect <string>  optional. Digest from --check.
  --out <string>  optional. Stage or local origin.
Flags:
  --check    Check only.
  --publish  Publish a checked set.
  --stage    Stage a signed update.
Global flags: --json, --strict, --help.
Side effects: writes-files.
Progress: none. Cancellation: per-file.
Refusals: push.update-refused, push.unavailable, push.evolution-refused, and the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "anyOf": [
    {
      "required": [
        "state",
        "target",
        "bootstrap_sha256",
        "bootstrap_provenance",
        "plan_decoding",
        "recovery",
        "release",
        "manifest_sha256",
        "manifest_bytes",
        "comparison"
      ]
    },
    {
      "required": [
        "profile",
        "admitted",
        "published",
        "verdict"
      ]
    },
    {
      "required": [
        "state",
        "target",
        "manifest_sha256",
        "manifest_bytes",
        "bootstrap_provenance",
        "plan_decoding",
        "sequence"
      ]
    },
    {
      "required": [
        "state",
        "changed",
        "excluded",
        "fleet_sha256",
        "comparison",
        "bootstrap_provenance",
        "plan_decoding"
      ]
    }
  ],
  "properties": {
    "admitted": {
      "type": "boolean"
    },
    "bootstrap_provenance": {
      "enum": [
        "unverified"
      ]
    },
    "bootstrap_sha256": {
      "type": "string"
    },
    "changed": {
      "type": "integer"
    },
    "comparison": {
      "type": "string"
    },
    "excluded": {
      "type": "integer"
    },
    "fleet_sha256": {
      "type": "string"
    },
    "ios_expressions": {
      "properties": {
        "status": {
          "enum": [
            "checked",
            "not checked"
          ]
        }
      },
      "required": [
        "status"
      ],
      "type": "object"
    },
    "ios_styles": {
      "properties": {
        "status": {
          "enum": [
            "partial",
            "not checked"
          ]
        }
      },
      "required": [
        "status"
      ],
      "type": "object"
    },
    "manifest_bytes": {
      "type": "integer"
    },
    "manifest_sha256": {
      "type": "string"
    },
    "plan_decoding": {
      "enum": [
        "pending",
        "passed"
      ]
    },
    "profile": {
      "type": "string"
    },
    "published": {
      "enum": [
        false
      ]
    },
    "recovery": {
      "type": "object"
    },
    "release": {
      "type": [
        "object",
        "null"
      ]
    },
    "sequence": {
      "type": [
        "integer",
        "null"
      ]
    },
    "state": {
      "enum": [
        "checked",
        "staged",
        "published",
        "unchanged"
      ]
    },
    "target": {
      "type": "string"
    },
    "verdict": {
      "type": "string"
    }
  },
  "type": "object"
}
```

### `symbolicate`

```text
exact symbolicate: Resolve a release fault record offline against a sidecar symbol archive.

Usage: exact symbolicate <fault> --symbols <path>

Symbolicates a release FaultRecord JSON file offline against a digest-matched
SymbolArchive JSON file.

Hosts: none; it takes no host.
Target: <fault>, required. Path to the release FaultRecord JSON file.
Arguments:
  --symbols <path>  required. Path to the sidecar SymbolArchive JSON file.
Global flags: --json, --strict, --help.
Side effects: none.
Progress: none. Cancellation: instant.
Refusals: the parser's.
`exact explain <id>` explains a refusal.
```

Its result, when it passes:

```json
{
  "additionalProperties": false,
  "properties": {
    "frames": {
      "type": "array"
    },
    "release_id": {
      "type": "string"
    },
    "summary": {
      "type": "string"
    }
  },
  "required": [
    "release_id",
    "summary",
    "frames"
  ],
  "type": "object"
}
```
