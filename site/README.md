# The site at https://atip.chorok.dev

A static site, served as a Cloudflare Worker with static assets on the custom domain `atip.chorok.dev`:

- `/2/<name>.schema.json`: the published JSON Schemas, at the path their `$id` names.
- `/spec/<file>.md`: the specification, and `/spec/<file>.schema.json`: a schema a specification publishes beside
  itself (the header schema of `ATIP-0000`), at the path its `$id` names.

`scripts/site.sh <directory>` builds it from `schema/` and `spec/` into a new or empty directory; it refuses any other, and deletes nothing itself. To deploy it, from `site/`:

```sh
bun install --frozen-lockfile
bun ../scripts/status.ts --run
rm -rf dist && ../scripts/site.sh dist
./node_modules/.bin/cf deploy --profile personal
```

`status.ts --run` generates `spec/STATUS.md`, the status table the site serves as `/spec/STATUS.md`; it needs cargo. The file is not tracked, and `site.sh` copies what is there.

`--profile personal` is required: the zone `chorok.dev` is in the owner's personal Cloudflare account, and outside a
bound directory the `cf` CLI answers with the default profile. The deploy is run by hand after a change to `schema/` or
`spec/` reaches `main`, and after a release, so that the status table shows the new versions.
