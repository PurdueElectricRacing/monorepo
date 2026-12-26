from pathlib import Path
import subprocess


def main() -> None:
    project_dir = Path(__file__).resolve().parent
    build_dir = project_dir / "build"
    toolchain = project_dir / "cmake" / "cm5-toolchain.cmake"

    subprocess.run(
        [
            "cmake",
            "-S", str(project_dir),
            "-B", str(build_dir),
            f"-DCMAKE_TOOLCHAIN_FILE={toolchain}",
        ],
        check=True,
    )
    subprocess.run(["cmake", "--build", str(build_dir), "--clean-first"], check=True)
    print(build_dir / "app")


if __name__ == "__main__":
    main()
