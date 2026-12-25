import { useEffect, useRef, useState } from 'react';
import * as THREE from 'three';
import { OrbitControls } from 'three/examples/jsm/controls/OrbitControls.js';
import { GLTFLoader } from 'three/examples/jsm/loaders/GLTFLoader.js';

export function ModelPreview({ base64, title }: { base64: string; title: string }) {
  const host = useRef<HTMLDivElement>(null);
  const [clips, setClips] = useState<string[]>([]);
  const [clip, setClip] = useState(0);
  const [error, setError] = useState('');
  const mixer = useRef<THREE.AnimationMixer | null>(null);
  const actions = useRef<THREE.AnimationAction[]>([]);
  useEffect(() => {
    const el = host.current;
    if (!el) return;
    let disposed = false;
    let renderer: THREE.WebGLRenderer;
    try { renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true }); }
    catch { setError('WebGL is unavailable on this device. Download the GLB to view it in a 3D editor.'); return; }
    renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
    renderer.outputColorSpace = THREE.SRGBColorSpace;
    el.appendChild(renderer.domElement);
    const scene = new THREE.Scene();
    scene.background = new THREE.Color(0x171b22);
    const camera = new THREE.PerspectiveCamera(38, 1, 0.01, 1000);
    const controls = new OrbitControls(camera, renderer.domElement);
    controls.enableDamping = true;
    scene.add(new THREE.HemisphereLight(0xfff1dd, 0x7186a0, 2.3));
    const key = new THREE.DirectionalLight(0xffffff, 2.7);
    key.position.set(4, 7, 5); scene.add(key);
    let model: THREE.Object3D | undefined;
    const release = (obj: THREE.Object3D) => obj.traverse((o) => {
      if (o instanceof THREE.Mesh) {
        o.geometry.dispose();
        for (const m of Array.isArray(o.material) ? o.material : [o.material]) {
          for (const v of Object.values(m)) if (v instanceof THREE.Texture) v.dispose();
          m.dispose();
        }
      }
    });
    try {
      const bytes = Uint8Array.from(atob(base64), c => c.charCodeAt(0));
      new GLTFLoader().parse(bytes.buffer, '', (gltf) => {
        if (disposed) { release(gltf.scene); return; }
        model = gltf.scene; scene.add(model);
        const box = new THREE.Box3().setFromObject(model);
        const center = box.getCenter(new THREE.Vector3());
        const size = Math.max(box.getSize(new THREE.Vector3()).length(), 0.01);
        controls.target.copy(center);
        camera.position.copy(center).add(new THREE.Vector3(1, 0.55, 1).normalize().multiplyScalar(size * 1.5));
        camera.near = size / 1000; camera.far = size * 100; camera.updateProjectionMatrix(); controls.update();
        const m = new THREE.AnimationMixer(model); mixer.current = m;
        actions.current = gltf.animations.map(a => m.clipAction(a));
        setClips(gltf.animations.map((a, i) => a.name || `Animation ${i + 1}`));
        setClip(0); actions.current[0]?.play();
      }, () => setError('Could not read the GLB model.'));
    } catch { setError('Invalid GLB data.'); }
    const resize = () => {
      const w = Math.max(el.clientWidth, 1), h = Math.max(el.clientHeight, 1);
      renderer.setSize(w, h); camera.aspect = w / h; camera.updateProjectionMatrix();
    };
    const observer = new ResizeObserver(resize); observer.observe(el); resize();
    const clock = new THREE.Clock();
    let frame = 0;
    const render = () => { frame = requestAnimationFrame(render); mixer.current?.update(Math.min(clock.getDelta(), 0.05)); controls.update(); renderer.render(scene, camera); };
    render();
    return () => {
      disposed = true; cancelAnimationFrame(frame); observer.disconnect(); controls.dispose();
      mixer.current?.stopAllAction(); mixer.current = null; actions.current = [];
      if (model) release(model);
      renderer.dispose(); renderer.domElement.remove();
    };
  }, [base64]);
  const download = () => {
    const bytes = Uint8Array.from(atob(base64), c => c.charCodeAt(0));
    const url = URL.createObjectURL(new Blob([bytes.buffer], { type: 'model/gltf-binary' }));
    const a = document.createElement('a'); a.href = url; a.download = title; a.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  };
  return <div className="flex flex-col h-full">
    <div className="flex items-center gap-2 p-2 text-xs border-b" style={{ borderColor: 'var(--border)' }}>
      <span className="truncate">{title}</span>
      <select value={clip} onChange={e => {
        const i = Number(e.target.value); actions.current.forEach(a => a.stop()); actions.current[i]?.reset().play(); setClip(i);
      }} className="ml-auto rounded px-1 py-1" aria-label="Animation">
        {clips.map((name, i) => <option key={i} value={i}>{name}</option>)}
      </select>
      <button onClick={download} className="rounded px-2 py-1 border">Download GLB</button>
    </div>
    <div ref={host} className="relative flex-1 min-h-0 overflow-hidden">
      {error && <div className="absolute p-3 text-sm text-red-400">{error}</div>}
    </div>
    <div className="px-3 py-1 text-xs text-[var(--text-muted)]">Drag to orbit · Scroll to zoom</div>
  </div>;
}
