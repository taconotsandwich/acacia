import argparse
import os
import subprocess
from pathlib import Path


def replace(source, before, after):
    if before not in source:
        raise ValueError(f"ASIO SDK sample changed; missing {before!r}")
    return source.replace(before, after)


def build(sdk, output, compiler, label, guid, floating):
    name = "AcaciaAsio" + label
    directory = output / name
    directory.mkdir(parents=True, exist_ok=True)
    header = (sdk / "driver/asiosample/asiosmpl.h").read_text()
    source = (sdk / "driver/asiosample/asiosmpl.cpp").read_text()
    # Tests write control values to files in the temporary directory; setting
    # the process environment would race the test and driver threads.
    source = '''#include <windows.h>
#include <cstdio>
#include <cstring>
#include <cwchar>
static bool acaciaControl(const wchar_t* name, char* value, size_t size) {
    wchar_t path[MAX_PATH + 64] = {};
    DWORD length = GetTempPathW(MAX_PATH + 1, path);
    if (length == 0 || length > MAX_PATH)
        return false;
    std::wcscat(path, name);
    FILE* file = _wfopen(path, L"rb");
    if (!file)
        return false;
    value[std::fread(value, 1, size - 1, file)] = 0;
    std::fclose(file);
    return true;
}
static bool acaciaFailure(const char* mode) {
    char value[32] = {};
    return acaciaControl(L"acacia-asio-test-failure", value, sizeof(value))
        && std::strcmp(value, mode) == 0;
}
''' + source
    source = replace(source, "\tASIOBufferInfo *info = bufferInfos;", '''
    bool hasInput = false, hasOutput = false;
    for (long index = 0; index < numChannels; ++index) {
        if (bufferInfos[index].isInput) hasInput = true;
        else hasOutput = true;
    }
    if (acaciaFailure("restore") || (acaciaFailure("prepare") && hasInput && hasOutput))
        return ASE_HWMalfunction;
\tASIOBufferInfo *info = bufferInfos;''')
    source = replace(source, "ASIOError AsioSample::start ()\n{", '''ASIOError AsioSample::start ()
{
    if (acaciaFailure("start") && activeInputs && activeOutputs)
        return ASE_HWMalfunction;''')
    source = replace(source, "void AsioSample::bufferSwitch ()\n{", '''void AsioSample::bufferSwitch ()
{
    char event[32] = {};
    if (started && callbacks &&
        acaciaControl(L"acacia-asio-test-event", event, sizeof(event))) {
        if (std::strcmp(event, "reset") == 0)
            callbacks->asioMessage(kAsioResetRequest, 0, nullptr, nullptr);
        else if (std::strcmp(event, "resync") == 0)
            callbacks->asioMessage(kAsioResyncRequest, 0, nullptr, nullptr);
        else if (std::strcmp(event, "buffer") == 0)
            callbacks->asioMessage(kAsioBufferSizeChange, 512, nullptr, nullptr);
        else if (std::strcmp(event, "rate") == 0)
            callbacks->sampleRateDidChange(44100.0);
        // Keep emitting the notice, without accessing buffers pending reset.
        return;
    }''')
    source = replace(source, "new short[blockFrames * 2]", "new short[blockFrames * 2]()")
    source = replace(source, "void AsioSample::input()\n{", '''void AsioSample::input()
{
    if (acaciaFailure("loopback")) {
        const long offset = toggle ? blockFrames : 0;
        for (long channel = 0; channel < activeInputs; ++channel) {
            short* input = inputBuffers[channel] + offset;
            if (activeOutputs)
                std::memcpy(input, outputBuffers[channel % activeOutputs] + offset,
                    blockFrames * sizeof(short));
            else
                std::memset(input, 0, blockFrames * sizeof(short));
        }
        return;
    }''')
    for before, after in [
        ("0x188135e1", guid),
        ("ASIOSample.dll", name + ".dll"),
        ("ASIO Sample Driver", "Acacia ASIO " + label),
        ('ASIO Sample"', "Acacia ASIO " + label + '"'),
        ("*minSize = *maxSize = *preferredSize = blockFrames;",
         "*minSize = 128; *maxSize = 512; *preferredSize = 256;"),
        ("*granularity = 0;", "*granularity = 128;"),
        ("HRESULT _stdcall Dll", 'extern "C" HRESULT __stdcall Dll'),
        # Keep started immutable until the callback thread has joined.
        ("started = false;\n\ttimerOff ();\t\t// de-activate 'hardware'",
         "timerOff ();\n\tstarted = false;"),
    ]:
        source = replace(source, before, after)
    for allocation in ["inputBuffers[i]", "outputBuffers[i]", "sineWave", "sawTooth"]:
        source = replace(source, "delete " + allocation, "delete[] " + allocation)
    if floating:
        header = replace(header, "short", "double")
        for before, after in [
            ("short", "double"),
            ("ASIOSTInt16LSB", "ASIOSTFloat64LSB"),
            ("ASIOSTInt16MSB", "ASIOSTFloat64MSB"),
            ("(double)0x7fff", "1.0"),
            ("(unsigned long)(blockFrames * 2)",
             "(unsigned long)(blockFrames * sizeof(double))"),
        ]:
            source = replace(source, before, after)

    timer = (sdk / "driver/asiosample/wintimer.cpp").read_text()
    for before, after in [
        ("#include <windows.h>", "#include <windows.h>\n#include <atomic>"),
        ("static bool done = false;", "static std::atomic<bool> done{false};"),
        # Exercise a callback already in flight when ASIOStop is called.
        ("theDriver->bufferSwitch ();\n\t\t\tSleep (theDriver->getMilliSeconds ());",
         "Sleep (theDriver->getMilliSeconds ());\n\t\t\ttheDriver->bufferSwitch ();"),
        ("WaitForSingleObject(ASIOThreadHandle, 1000);",
         "{ WaitForSingleObject(ASIOThreadHandle, INFINITE); CloseHandle(ASIOThreadHandle); }"),
    ]:
        timer = replace(timer, before, after)
    (directory / "asiosmpl.h").write_text(header)
    (directory / "asiosmpl.cpp").write_text(source)
    (directory / "wintimer.cpp").write_text(timer)
    (directory / "entry.cpp").write_text(
        "#include <windows.h>\n"
        "BOOL WINAPI DllEntryPoint(HINSTANCE,ULONG,LPVOID);\n"
        'extern "C" BOOL WINAPI DllMain(HINSTANCE h,DWORD r,LPVOID p) '
        "{ return DllEntryPoint(h,r,p); }\n"
    )
    exports = directory / "exports.def"
    exports.write_text(
        "EXPORTS\nDllGetClassObject\nDllCanUnloadNow\n"
        "DllRegisterServer\nDllUnregisterServer\n"
    )
    command = [
        compiler, "-std=c++14", "-O1", "-shared", "-static-libgcc",
        "-static-libstdc++", "-fpermissive", "-I" + str(sdk / "common"),
        "-I" + str(directory), str(directory / "asiosmpl.cpp"),
        str(directory / "wintimer.cpp"), str(directory / "entry.cpp"),
        str(sdk / "common/combase.cpp"), str(sdk / "common/dllentry.cpp"),
        str(sdk / "common/register.cpp"), str(exports), "-lole32", "-luuid",
        "-ladvapi32", "-luser32", "-lwinmm", "-o", str(output / (name + ".dll")),
    ]
    print("Checking: build SDK-derived ASIO fixture " + name, flush=True)
    subprocess.run(command, check=True)


def main():
    parser = argparse.ArgumentParser(description="Build ASIO SDK sample drivers for asio_driver tests")
    parser.add_argument("--sdk", type=Path, default=os.environ.get("CPAL_ASIO_DIR"))
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--cxx", default="x86_64-w64-mingw32-g++", help="MinGW C++ compiler")
    args = parser.parse_args()
    if args.sdk is None:
        parser.error("provide --sdk or CPAL_ASIO_DIR")
    sdk, output = args.sdk.resolve(), args.output.resolve()
    for label, guid, floating in [("A", "0x3acac1a1", False), ("B", "0x3acac1b1", True)]:
        build(sdk, output, args.cxx, label, guid, floating)


if __name__ == "__main__":
    main()
