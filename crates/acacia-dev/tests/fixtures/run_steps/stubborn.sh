# Keeps running through TERM, counting each one in $RUN_STEPS_STATE/<name>.terms,
# until KILL stops it.
trap 'echo TERM >>"$RUN_STEPS_STATE/$1.terms"' TERM
echo $$ >"$RUN_STEPS_STATE/$1.tmp"
mv "$RUN_STEPS_STATE/$1.tmp" "$RUN_STEPS_STATE/$1.pid"
while :; do
    sleep 0.1
done
