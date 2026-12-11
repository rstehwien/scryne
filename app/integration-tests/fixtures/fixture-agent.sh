#!/bin/sh
# The TUI sandbox's fixture agent: it works, asks a question and waits for
# an answer, then finishes; answered `n`, it reports an error instead and
# waits, in error, until it is ended. It reports each state with OSC 7501,
# as a real agent's hooks do, so attention arises without a real agent.
# Its launch profile's resume rule types `resumed` when it is resumed,
# which it takes as the answer.

report() { printf '\033]7501;%s\033\134' "$1"; }
b64() { printf '%s' "$1" | base64 | tr -d '\n'; }

report "state=working:app=fixture:msg=$(b64 'Reading the fixtures')"
echo "fixture agent: reading the fixtures..."
sleep 2
report "state=blocked:kind=question:app=fixture:msg=$(b64 'Continue? Answer y or n')"
printf 'Continue? [y/n] '
read -r answer
case $answer in
n*)
    report "state=error:app=fixture:msg=$(b64 'Stopped: answered n')"
    echo "fixture agent: you answered '$answer'; stopped."
    read -r _
    exit 1
    ;;
esac
report "state=working:app=fixture:msg=$(b64 'Finishing')"
echo "fixture agent: you answered '$answer'; finishing..."
sleep 1
report "state=done:app=fixture:msg=$(b64 'Finished the fixture task')"
echo "fixture agent: done."
sleep 1
