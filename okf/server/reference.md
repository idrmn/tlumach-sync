---
type: Reference
title: tlumach-server reference
description: The sync server's connect keys, roles, people actions, op permissions and requests.
---

# tlumach-server reference

Setup: [README](../../server/README.md).

## Connect key

`HMAC-SHA384(server secret, user id, key version)`. The database stores only the version. A key goes only into the answer to the asker's signed request and is never logged.

## Roles

Top down. A person manages only people below their own role.

- **Admin**: one person, set by `init --admin`; cannot be removed or demoted. All projects.
- **Lead**: made Lead by the Admin. All projects, without membership.
- **Editor, Translator**: project members. Only the projects they are added to.

## People actions

| Action | Effect | Who |
|---|---|---|
| Invite | Adds a person by name as Editor or Translator; someone already in the project keeps their role; an unknown name creates a person. Returns their connect key, the same in every project. | Admin, Lead |
| Change role | Editor or Translator | Admin, Lead |
| New key | Issues a new key; the old one stops at once | Admin, Lead |
| Remove from project | Stops syncing the project; their work stays | Admin, Lead |
| Make Lead, Remove Lead | A Lead works in all projects, creates projects, manages Editors and Translators | Admin |
| Remove from server | Leaves all projects; the key stops working | Admin, Lead |

Refused:

- 403 `<name>'s role is not below yours`: a change to a person not below the asker.
- 403 `you give only roles below your own`: a role not below the asker's own.
- 403 `only the Admin and Leads do this`: any change by an Editor or Translator.
- 400: a project role other than Editor or Translator.

## Op permissions

By role in the project (`sync/src/role.rs`). The server refuses any other op.

| Action | Admin | Lead | Editor | Translator |
|---|---|---|---|---|
| Files (add, update, delete), project settings, ignored words, rules turned off | yes | yes | no | no |
| Hide rows, Pre-translate, Upload translations | yes | yes | no | no |
| Approve or take approval off, Replace all | yes | yes | yes | no |
| Edit or delete a term | yes | yes | yes | no |
| Add a term | yes | yes | yes | yes |
| Save a translation, write comments | yes | yes | yes | yes |
| Delete someone else's comment | yes | yes | no | no |

- A term the project lacks counts as added, one it has as edited.
- Anyone deletes their own last comment in an open thread.
- Pre-translate and Replace all arrive as saved rows and are checked as such.

## Requests

All signed. A refusal is `{"error": reason}`.

| Request | Body | Answer |
|---|---|---|
| `GET /me` | none | `role` (`"admin"`, `"lead"`, or `null` for a member) and the person's projects, each with their role and its people |
| `POST /projects` | `{"name": "Pillars", "source_language": "en", "target_language": "uk"}` | the new project as in `/me`; 403 for Editor or Translator, 409 if the name exists |
| `POST /projects/{project}/members` | `{"name": "Olena", "role": "editor"}` | `{"key": "tlumach://…"}`, the person's current key |
| `PUT /projects/{project}/members/{user}` | `{"role": "translator"}` | 204 |
| `DELETE /projects/{project}/members/{user}` | none | 204 |
| `POST /users/{user}/key` | none | `{"key": "tlumach://…"}` |
| `GET /users/{user}/projects` | none | names of the projects the person is a member of |
| `PUT /users/{user}/lead` | `{"lead": true}` | 204; Admin only |
| `DELETE /users/{user}` | none | 204 |
