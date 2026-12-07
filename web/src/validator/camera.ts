import jsQR from 'jsqr'

const SCAN_INTERVAL_MS = 150
const MAX_SIDE = 640

export type CameraFailure = 'unsupported' | 'denied' | 'unavailable'

/** Opens the camera in `video` and reports every QR code seen until `signal` aborts. */
export async function scan(video: HTMLVideoElement, onCode: (text: string) => void, signal: AbortSignal): Promise<CameraFailure | null> {
  // Browsers expose the camera only on HTTPS or localhost.
  if (!navigator.mediaDevices?.getUserMedia) return 'unsupported'
  let stream: MediaStream
  try {
    stream = await navigator.mediaDevices.getUserMedia({ video: { facingMode: { ideal: 'environment' } }, audio: false })
  } catch (error) {
    return error instanceof DOMException && error.name === 'NotAllowedError' ? 'denied' : 'unavailable'
  }
  const stop = () => stream.getTracks().forEach(track => track.stop())
  if (signal.aborted) {
    stop()
    return null
  }
  signal.addEventListener('abort', stop, { once: true })
  video.srcObject = stream
  try {
    await video.play()
  } catch {
    if (signal.aborted) return null
    stop()
    return 'unavailable'
  }

  const canvas = document.createElement('canvas')
  const context = canvas.getContext('2d', { willReadFrequently: true })
  if (!context) {
    stop()
    return 'unavailable'
  }
  return new Promise(resolve => {
    const timer = window.setInterval(() => {
      if (video.readyState < HTMLMediaElement.HAVE_CURRENT_DATA || !video.videoWidth) return
      const scale = Math.min(1, MAX_SIDE / Math.max(video.videoWidth, video.videoHeight))
      canvas.width = Math.round(video.videoWidth * scale)
      canvas.height = Math.round(video.videoHeight * scale)
      context.drawImage(video, 0, 0, canvas.width, canvas.height)
      const image = context.getImageData(0, 0, canvas.width, canvas.height)
      const code = jsQR(image.data, image.width, image.height, { inversionAttempts: 'dontInvert' })
      if (code?.data) onCode(code.data)
    }, SCAN_INTERVAL_MS)
    const finish = (failure: CameraFailure | null) => {
      window.clearInterval(timer)
      resolve(failure)
    }
    signal.addEventListener('abort', () => finish(null), { once: true })
    // The camera was unplugged or taken by the system.
    stream.getVideoTracks()[0]?.addEventListener('ended', () => finish('unavailable'), { once: true })
  })
}
