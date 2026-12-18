def valid_inconclusive_benchmark:
  . as $metric | .exit_code == 3 and .benchmark_status == "inconclusive" and
  (.benchmark_token | type == "string" and length > 0) and
  (.benchmark_advisory | type == "string" and contains("INCONCLUSIVE")) and
  (.benchmark | .schema == 0 and .tool == "acacia-bench" and .status == "inconclusive" and
    (.action | IN("run","compare")) and .token == $metric.benchmark_token);

def valid_io_accounting:
  . == null or (type == "object" and
    (.rbytes | type == "number" and . >= 0) and
    (.wbytes | type == "number" and . >= 0) and
    (.rios | type == "number" and . >= 0) and
    (.wios | type == "number" and . >= 0));

def valid_pressure_entry:
  . == null or (type == "object" and
    (.some_total_usec | type == "number" and . >= 0) and
    (.full_total_usec | . == null or (type == "number" and . >= 0)));

def valid_pressure_accounting:
  . == null or (type == "object" and
    (.cpu | valid_pressure_entry) and
    (.memory | valid_pressure_entry) and
    (.io | valid_pressure_entry));

def valid_phases:
  type == "object" and
  (.unpack_seconds | type == "number" and . >= 0) and
  (.plan_seconds | type == "number" and . >= 0) and
  (.workload_seconds | type == "number" and . >= 0) and
  (.artifacts_seconds | type == "number" and . >= 0);

def valid_attempt($spec; $contract; $attempt):
  (if $spec.android != null then 1 else 0 end) as $boot |
  (if $spec.android != null then ["--keep-going"] else [] end) as $suffix |
  type == "object" and .schema == 1 and .run == $spec.id and .attempt == $attempt and
  .source == $spec.source and .image == $spec.image and .input_sha256 == $contract and
  (.started | type == "number") and (.finished | type == "number") and .finished >= .started and
  (.metrics | type == "array") and (.outcome | IN("passed","failed","timed-out","cancelled","infrastructure-failed")) and
  ((has("io_accounting") | not) or (.io_accounting | valid_io_accounting)) and
  ((has("pressure_accounting") | not) or (.pressure_accounting | valid_pressure_accounting)) and
  ((has("phases") | not) or (.phases | valid_phases)) and
  (if .outcome == "passed" then
    (.metrics | length) == ($boot + $spec.iterations + (if $spec.command == null then 1 else 0 end)) and
    all(.metrics[]; .command_outcome == "passed" and (.exit_code == 0 or valid_inconclusive_benchmark) and .cleanup_forced == false) and
    (.metrics[:$boot] | all(.command[-1] == "_android-wait")) and
    (.metrics[$boot:] as $commands |
      if $spec.command != null then all($commands[]; .command == $spec.command + $suffix) else
      ($spec.tiers + [$spec.skip_tiers[] | "--skip-tier", .] + [$spec.only[] | "--only", .] +
        ["--engine-profile", "full"]) as $selection |
      $commands[0].command == (["just","plan"] + $selection + ["--json"]) and
      all($commands[1:][]; .command | .[:length - 1 - ($suffix | length)] == (["just","check"] + $selection + ["--log-dir"]) and
        .[length - ($suffix | length):] == $suffix) end) and
    .supervision.timed_out == false and .supervision.exit_code == 0 and
    .supervision.deadline_seconds == $spec.deadline and .supervision.elapsed_seconds < $spec.deadline and
    has("io_accounting") and has("pressure_accounting") and (.phases | valid_phases) and
    (if ($spec.artifacts | length) > 0 then .artifacts != null and .artifacts.missing == [] else true end)
   else true end);

def valid_receipt($spec; $contract):
  .schema == 1 and .id == $spec.id and .source == $spec.source and .image == $spec.image and
  .input_sha256 == $contract and .terminal == true and
  (.files | type == "array") and all(.files[]; (.path|type)=="string" and (.sha256|test("^[a-f0-9]{64}$")) and (.bytes|type)=="number") and
  (.evidence_errors | type == "array") and (.attempts | type == "array") and
  (.outcome | IN("passed","failed","timed-out","cancelled","infrastructure-failed")) and
  (if .outcome == "passed" then (.evidence_errors|length)==0 and (.attempts|length)>0 and
    all(.attempts[]; .outcome == "passed" and valid_attempt($spec; $contract; .attempt)) else true end);
