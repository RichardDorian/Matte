import { useEffect, useRef, useState } from "react";
import homeScreen from "../assets/home.webp";
import tvModel from "../assets/tv.glb?url";

export function Television({ alt }: { alt: string }) {
  const container = useRef<HTMLDivElement>(null);
  const [ready, setReady] = useState(false);

  useEffect(() => {
    const element = container.current;
    if (!element) return;

    let disposed = false;
    let cleanup = () => {};

    void Promise.all([import("three"), import("three/addons/loaders/GLTFLoader.js")])
      .then(async ([THREE, { GLTFLoader }]) => {
        if (disposed) return;
        const renderer = new THREE.WebGLRenderer({ alpha: true, antialias: true });
        renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
        renderer.outputColorSpace = THREE.SRGBColorSpace;
        element.appendChild(renderer.domElement);

        const scene = new THREE.Scene();
        const camera = new THREE.PerspectiveCamera(32, 1, 0.1, 100);
        camera.position.set(0, 0, 12.5);
        scene.add(new THREE.HemisphereLight(0xffffff, 0x38332e, 2));
        const light = new THREE.DirectionalLight(0xffffff, 2);
        light.position.set(-3, 5, 6);
        scene.add(light);

        let update = () => renderer.render(scene, camera);
        const resize = () => {
          const { clientWidth, clientHeight } = element;
          renderer.setSize(clientWidth, clientHeight, false);
          camera.aspect = clientWidth / clientHeight;
          camera.updateProjectionMatrix();
          update();
        };
        let texture: import("three").Texture | undefined;
        const observer = new ResizeObserver(resize);
        observer.observe(element);
        cleanup = () => {
          observer.disconnect();
          window.removeEventListener("scroll", update);
          scene.traverse((object) => {
            if (object instanceof THREE.Mesh) {
              object.geometry.dispose();
              const materials = Array.isArray(object.material)
                ? object.material
                : [object.material];
              materials.forEach((material) => material.dispose());
            }
          });
          texture?.dispose();
          renderer.dispose();
          renderer.domElement.remove();
        };
        texture = await new THREE.TextureLoader().loadAsync(homeScreen);
        if (disposed) {
          texture.dispose();
          return;
        }
        texture.colorSpace = THREE.SRGBColorSpace;
        texture.flipY = false;
        const gltf = await new GLTFLoader().loadAsync(tvModel);
        if (disposed) {
          gltf.scene.traverse((object) => {
            if (object instanceof THREE.Mesh) {
              object.geometry.dispose();
              const materials = Array.isArray(object.material)
                ? object.material
                : [object.material];
              materials.forEach((material) => material.dispose());
            }
          });
          return;
        }
        let screen: import("three").MeshBasicMaterial | undefined;
        gltf.scene.traverse((object) => {
          if (object instanceof THREE.Mesh && object.material.name === "Screen") {
            object.material.dispose();
            screen = new THREE.MeshBasicMaterial({ map: texture });
            object.material = screen;
          }
        });
        const center = new THREE.Box3().setFromObject(gltf.scene).getCenter(new THREE.Vector3());
        gltf.scene.position.sub(center);
        gltf.scene.rotation.y = -0.035;
        scene.add(gltf.scene);
        const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
        update = () => {
          const distance = document.documentElement.scrollHeight - window.innerHeight;
          const progress = reducedMotion ? 1 : Math.min(1, Math.max(0, window.scrollY / distance));
          const fit =
            Math.max(5.2 / camera.aspect, 3.61) /
            (2 * Math.tan(THREE.MathUtils.degToRad(camera.fov / 2)));
          camera.position.z = fit * (1.45 - progress * 0.75);
          screen?.color.setScalar(progress);
          renderer.render(scene, camera);
        };
        window.addEventListener("scroll", update, { passive: true });
        resize();
        setReady(true);
      })
      .catch(() => {});

    return () => {
      disposed = true;
      cleanup();
    };
  }, []);

  return (
    <div className="tv-view" ref={container} role="img" aria-label={alt}>
      <img
        className={ready ? "tv-fallback tv-fallback-hidden" : "tv-fallback"}
        src={homeScreen}
        alt=""
      />
    </div>
  );
}
