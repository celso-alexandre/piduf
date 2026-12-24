#!/bin/sh
# A private Qt symbol ties the program to one Qt version: it would not start on the next.
if nm -D --undefined-only "$1" | grep PRIVATE_API; then echo "test release::no_private_qt ... FAILED"; exit 1; fi
echo "test release::no_private_qt ... ok"
