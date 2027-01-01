# Pushing from this host

The token that pushes to this repo lives in `/data/home/.kf/gh` and is read by a helper script,
`/data/home/.kf/git-cred.sh`, which git calls through this repo's own config:

    git config --local credential.helper '!/data/home/.kf/git-cred.sh'

Nothing on the command line carries the token. The inline helper is the shape to avoid, because
`$(cat /data/home/.kf/gh)` is expanded into the arguments of the git process:

    git -c credential.helper='!f() { echo password=$(cat /data/home/.kf/gh); }; f' push

Any process listing on the host can read another process's arguments, so that shape hands the token
to every user on the box for as long as the push runs. A helper that reads the file itself keeps it
in the helper's own output and nowhere else.

The remote URL is a plain https URL with no credentials in it, for the same reason: a URL with a
token in it is written to `.git/config` and printed by `git remote -v`.
