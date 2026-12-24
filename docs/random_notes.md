# Random Notes

When you run cargo package, cargo consults the index for each package. The index
used depends on which registry the package is from. In our case, we are only
interested in crates.io.

For our build / package environment, we don't want to provide the environment
with unrestricted internet access. Instead, we'll host a mirror of the index on
the server, and expose it using a vsock. For general internet access, we'll have
it go through a tap device, sniff it, and let it go on its merry way (or
swallowing it).

cargo version will be the most challenging, as there is no way other than
rust-toolchain.toml to know what version of cargo was used. Without this, I
think we build it on both and store both of them maybe?

We can use min hashing to determine similarity.

Cargo has a nightly feature for putting publish timestamp in each entry for a
crate in the index. This makes it easy to build at a particular timestamp
because you ignore any timestamp that's newer than your selected time. The
tracker for this is at: https://github.com/rust-lang/cargo/issues/16271 . It
doesn't seem to have made much progress, so I think for now we just do the index
approach for now

the crates.io index periodically squashes the entire existing history into 1
commit for performance reasons. This means we may have to store the entire tree
object of the last commit we handled, as the commits may disappear. We need to
diff the trees. Another thing is that is I maintain a local copy of the index,
and create a ref to it, then git cant delete the backing objects that the tree
refers to, so storing the ref is good enough, no need for the tree. We should
break up the entire diff into chunks of say 20, that way a failure doesn't cost
us the entire run. This means our processing tables need to be idempotent as a
crate may be processed multiple times. We also use +fetch for the upstream
master since we just want our master to look like theirs, and we don't risk
losing any work.

When dealing with git / path deps, the time-travel doesn't filter those, or
packages without the published_at timestamp. We will need special handling for
those. Git should be a bit simpler, as we can use the commit history.

We can use a bare repo to avoid the file overhead of needing to maintain the
working tree.
