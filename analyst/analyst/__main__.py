import os

import uvicorn

from .api import create_app

if __name__ == "__main__":
    uvicorn.run(create_app(), host=os.environ.get("ANALYST_HOST", "0.0.0.0"), port=int(os.environ.get("ANALYST_PORT", "8000")))
