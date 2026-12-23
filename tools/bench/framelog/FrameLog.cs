// LabAPI plugin for the original server: writes the CLOCK_MONOTONIC time of every
// Update, in nanoseconds, to the file in SL_FRAMES. The `tps` command can't be used
// there, because it always answers 50.
using System;
using System.Diagnostics;
using System.IO;
using LabApi.Loader.Features.Plugins;
using UnityEngine;

public class FrameLog : Plugin
{
    public override string Name { get { return "FrameLog"; } }
    public override string Description { get { return "Frame times for tools/bench"; } }
    public override string Author { get { return "rust-sl"; } }
    public override Version Version { get { return new Version(1, 0, 0); } }
    public override Version RequiredApiVersion { get { return new Version(2, 0, 0); } }
    GameObject counter;

    public override void Enable()
    {
        if (string.IsNullOrEmpty(Environment.GetEnvironmentVariable("SL_FRAMES")))
            return;
        counter = new GameObject("FrameLog");
        UnityEngine.Object.DontDestroyOnLoad(counter);
        counter.AddComponent<Counter>();
    }

    public override void Disable()
    {
        if (counter != null)
            UnityEngine.Object.Destroy(counter);
    }
}

public class Counter : MonoBehaviour
{
    readonly BinaryWriter file = new BinaryWriter(File.Create(Environment.GetEnvironmentVariable("SL_FRAMES")));
    long flushed;

    void Update()
    {
        long now = Stopwatch.GetTimestamp() * (1000000000L / Stopwatch.Frequency);
        file.Write(now);
        if (now - flushed > 500000000L)
        {
            file.Flush();
            flushed = now;
        }
    }
}
