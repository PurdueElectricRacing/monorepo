from pathlib import Path
import subprocess


def main() -> None:
    project_dir = Path(__file__).resolve().parent
    output = project_dir / "build" / "torque-vectoring"
    output.parent.mkdir(exist_ok=True)

    subprocess.run(
        [
            "aarch64-unknown-linux-gnu-g++",
            "-std=c++20",
            "-O2",
            "-static",
            str(project_dir / "main.cpp"),
            "-o",
            str(output),
        ],
        check=True,
    )
    print(output)


if __name__ == "__main__":
    main()
