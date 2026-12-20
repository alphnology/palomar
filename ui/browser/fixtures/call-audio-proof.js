// Browser-only diagnostic. No microphone, external ICE server or audible output.
export async function startAudioProof({
  tone = true,
  codec = "audio/opus",
  signal,
} = {}) {
  const context = new AudioContext({
    sampleRate: 48000,
    sinkId: { type: "none" },
  });
  const receiverContext = new AudioContext({
    sampleRate: 48000,
    sinkId: { type: "none" },
  });
  const sender = new RTCPeerConnection({ iceServers: [] });
  const receiver = new RTCPeerConnection({ iceServers: [] });
  const oscillator = context.createOscillator();
  const source = context.createMediaStreamDestination();
  const analyser = receiverContext.createAnalyser();
  const level = context.createGain();
  const received = [];
  const playback = document.createElement("audio");
  playback.volume = 0;
  document.body.append(playback);
  let input;
  let playbackError = false;
  let closed = false;
  let started = false;
  const cleanups = new Set();
  const close = async () => {
    if (closed) return;
    closed = true;
    signal?.removeEventListener("abort", abort);
    for (const cancel of cleanups) cancel();
    cleanups.clear();
    playback.pause();
    playback.srcObject = null;
    playback.remove();
    sender.close();
    receiver.close();
    if (started) oscillator.stop();
    oscillator.disconnect();
    input?.disconnect();
    analyser.disconnect();
    level.disconnect();
    for (const track of [...source.stream.getTracks(), ...received])
      track.stop();
    await Promise.all([context.close(), receiverContext.close()]);
  };
  const abort = () => {
    void close();
  };
  signal?.addEventListener("abort", abort, { once: true });
  const ice = (peer) =>
    new Promise((resolve, reject) => {
      const finish = (error) => {
        clearTimeout(timer);
        peer.removeEventListener("icegatheringstatechange", changed);
        cleanups.delete(cancel);
        if (error) reject(error);
        else resolve();
      };
      const cancel = () => finish(new Error("Proof cancelled"));
      const changed = () => {
        if (peer.iceGatheringState === "complete") finish();
      };
      const timer = setTimeout(
        () => finish(new Error("ICE gathering timed out")),
        8000,
      );
      cleanups.add(cancel);
      peer.addEventListener("icegatheringstatechange", changed);
      changed();
    });
  try {
    if (signal?.aborted) throw new Error("Proof cancelled");
    oscillator.frequency.value = 440;
    level.gain.value = tone ? 1 : 0;
    oscillator.connect(level).connect(source);
    oscillator.start();
    started = true;
    await Promise.all([context.resume(), receiverContext.resume()]);

    analyser.fftSize = 8192;
    analyser.connect(receiverContext.destination);
    receiver.ontrack = ({ track }) => {
      received.push(track);
      input = receiverContext.createMediaStreamSource(new MediaStream([track]));
      input.connect(analyser);
      playback.srcObject = new MediaStream([track]);
      void playback.play().catch(() => {
        playbackError = true;
      });
    };
    const transceiver = sender.addTransceiver(
      source.stream.getAudioTracks()[0],
      { direction: "sendonly" },
    );
    const codecs =
      RTCRtpSender.getCapabilities("audio")?.codecs.filter(
        (candidate) => candidate.mimeType.toLowerCase() === codec.toLowerCase(),
      ) ?? [];
    if (codecs.length === 0)
      throw new Error("Requested audio codec is unavailable");
    transceiver.setCodecPreferences(codecs);
    await sender.setLocalDescription(await sender.createOffer());
    await ice(sender);
    await receiver.setRemoteDescription(sender.localDescription);
    await receiver.setLocalDescription(await receiver.createAnswer());
    await ice(receiver);
    await sender.setRemoteDescription(receiver.localDescription);
    return {
      close,
      async measure() {
        if (closed) throw new Error("Proof closed");
        if (playbackError) throw new Error("Silent remote playback failed");
        const stats = [...(await receiver.getStats()).values()];
        const inbound = stats.find(
          (entry) => entry.type === "inbound-rtp" && entry.kind === "audio",
        );
        const samples = new Float32Array(analyser.fftSize);
        analyser.getFloatTimeDomainData(samples);
        const rms = Math.sqrt(
          samples.reduce((sum, sample) => sum + sample * sample, 0) /
            samples.length,
        );
        const spectrum = new Float32Array(analyser.frequencyBinCount);
        analyser.getFloatFrequencyData(spectrum);
        let peak = 0;
        for (let i = 1; i < spectrum.length; i++)
          if (spectrum[i] > spectrum[peak]) peak = i;
        return {
          bytes: inbound?.bytesReceived ?? 0,
          samples: inbound?.totalSamplesReceived ?? 0,
          rms,
          frequency: (peak * context.sampleRate) / analyser.fftSize,
          codec: stats.find((entry) => entry.id === inbound?.codecId)?.mimeType,
          states: [sender.connectionState, receiver.connectionState],
        };
      },
      resources() {
        return {
          peers: [sender.connectionState, receiver.connectionState],
          tracks: [...source.stream.getTracks(), ...received].map(
            (track) => track.readyState,
          ),
          contexts: [context.state, receiverContext.state],
        };
      },
    };
  } catch (error) {
    await close();
    throw error;
  }
}
